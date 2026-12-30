use std::{
    env,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{self, Child, ChildStdin, Stdio},
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    thread,
    time::Duration,
};

use ledger_core::{
    Account, AccountId, AccountKind, Actor, Command, Currency, Error, Event, Request,
    RequestedKind, State, Transfer, TransferId, UserId,
};
use serde_json::{Value, json};

/// The result of one request and the whole ledger after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub result: Result<Event, Error>,
    pub accounts: Vec<Account>,
    pub transfers: Vec<Transfer>,
}

impl Outcome {
    pub fn new(result: Result<Event, Error>, state: &State) -> Self {
        Self {
            result,
            accounts: state.accounts.values().cloned().collect(),
            transfers: state.transfers.values().cloned().collect(),
        }
    }
}

/// How long the model may take for one answer. It normally takes microseconds.
const PATIENCE: Duration = Duration::from_secs(30);

/// The Lean model, running as a separate process.
pub struct Model {
    process: Process,
    /// Whether every request so far got an answer.
    healthy: bool,
}

impl Model {
    /// Starts the model with an empty ledger.
    ///
    /// # Panics
    ///
    /// If the model has not been built. `mise run model:build` builds it.
    pub fn start() -> Self {
        Self {
            process: Process::start(),
            healthy: true,
        }
    }

    /// Goes back to an empty ledger, in a new process if the last one failed.
    pub fn reset(&mut self) {
        if !self.healthy {
            *self = Self::start();
        }
        self.process.send(&json!("reset"));
    }

    /// # Panics
    ///
    /// If the model stops, takes too long or replies with something unexpected.
    pub fn execute(&mut self, request: &Request) -> Outcome {
        self.healthy = false;
        self.process.send(&request_to_json(request));
        let line = match self.process.replies.recv_timeout(PATIENCE) {
            Ok(line) => line,
            Err(RecvTimeoutError::Timeout) => panic!("the model hangs at {request:?}"),
            Err(RecvTimeoutError::Disconnected) => panic!("the model stopped at {request:?}"),
        };
        let reply = serde_json::from_str(&line)
            .unwrap_or_else(|error| panic!("the model replied with {line:?}: {error}"));
        let outcome =
            outcome_from_json(&reply).unwrap_or_else(|| panic!("the model replied with {line:?}"));
        self.healthy = true;
        outcome
    }
}

struct Process {
    child: Child,
    input: ChildStdin,
    /// Lines from the model, read by a thread so that waiting can end.
    replies: Receiver<String>,
}

impl Process {
    fn start() -> Self {
        let path = env::var_os("LEDGER_MODEL").map_or_else(
            || {
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../model/.lake/build/bin/ledger-model")
            },
            PathBuf::from,
        );
        let mut child = process::Command::new(&path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap_or_else(|error| {
                panic!(
                    "cannot start the Lean model at {}: {error}. Run `mise run model:build` first.",
                    path.display()
                )
            });
        let input = child.stdin.take().expect("stdin is piped");
        let output = BufReader::new(child.stdout.take().expect("stdout is piped"));
        let (sender, replies) = mpsc::channel();
        thread::spawn(move || {
            for line in output.lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            child,
            input,
            replies,
        }
    }

    fn send(&mut self, message: &Value) {
        // A model that stopped is reported when its answer is missing.
        let _ = writeln!(self.input, "{message}");
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn request_to_json(request: &Request) -> Value {
    let actor = match request.actor {
        Actor::User(id) => json!({ "user": id.0 }),
        Actor::Operator(id) => json!({ "operator": id.0 }),
    };
    let command = match &request.command {
        Command::OpenAccount { kind, currency } => json!({
            "type": "openAccount",
            "kind": match kind {
                RequestedKind::Customer => "customer",
                RequestedKind::System => "system",
            },
            "currency": currency.as_str(),
        }),
        Command::PostTransfer {
            source,
            destination,
            amount,
        } => json!({
            "type": "postTransfer",
            "source": source.0,
            "destination": destination.0,
            "amount": amount,
        }),
        Command::ReverseTransfer { transfer } => json!({
            "type": "reverseTransfer",
            "transfer": transfer.0,
        }),
    };
    json!({ "actor": actor, "key": request.key.as_str(), "command": command })
}

fn outcome_from_json(reply: &Value) -> Option<Outcome> {
    let result = &reply["result"];
    let result = match result.get("ok") {
        Some(event) => Ok(event_from_json(event)?),
        None => Err(error_from_json(&result["error"])?),
    };
    let accounts = reply["accounts"].as_array()?.iter();
    let transfers = reply["transfers"].as_array()?.iter();
    Some(Outcome {
        result,
        accounts: accounts.map(account_from_json).collect::<Option<_>>()?,
        transfers: transfers.map(transfer_from_json).collect::<Option<_>>()?,
    })
}

fn event_from_json(json: &Value) -> Option<Event> {
    let id = id_from_json(&json["id"])?;
    match json["type"].as_str()? {
        "accountOpened" => Some(Event::AccountOpened {
            id: AccountId(id),
            kind: kind_from_json(&json["kind"])?,
            currency: currency_from_json(&json["currency"])?,
        }),
        "transferPosted" => Some(Event::TransferPosted {
            id: TransferId(id),
            transfer: transfer_from_json(&json["transfer"])?,
        }),
        _ => None,
    }
}

fn error_from_json(json: &Value) -> Option<Error> {
    Some(match json.as_str()? {
        "forbidden" => Error::Forbidden,
        "keyConflict" => Error::KeyConflict,
        "amountNotPositive" => Error::AmountNotPositive,
        "sameAccount" => Error::SameAccount,
        "accountNotFound" => Error::AccountNotFound,
        "currencyMismatch" => Error::CurrencyMismatch,
        "transferNotFound" => Error::TransferNotFound,
        "isReversal" => Error::IsReversal,
        "alreadyReversed" => Error::AlreadyReversed,
        "insufficientFunds" => Error::InsufficientFunds,
        "overflow" => Error::Overflow,
        _ => return None,
    })
}

fn account_from_json(json: &Value) -> Option<Account> {
    Some(Account {
        kind: kind_from_json(&json["kind"])?,
        currency: currency_from_json(&json["currency"])?,
        balance: json["balance"].as_i64()?,
    })
}

fn transfer_from_json(json: &Value) -> Option<Transfer> {
    Some(Transfer {
        source: AccountId(id_from_json(&json["source"])?),
        destination: AccountId(id_from_json(&json["destination"])?),
        amount: json["amount"].as_i64()?,
        reverses: match &json["reverses"] {
            Value::Null => None,
            id => Some(TransferId(id_from_json(id)?)),
        },
    })
}

fn kind_from_json(json: &Value) -> Option<AccountKind> {
    if json == "system" {
        return Some(AccountKind::System);
    }
    let owner = id_from_json(&json["customer"])?;
    Some(AccountKind::Customer(UserId(owner)))
}

fn currency_from_json(json: &Value) -> Option<Currency> {
    Currency::parse(json.as_str()?).ok()
}

fn id_from_json(json: &Value) -> Option<u32> {
    json.as_u64()?.try_into().ok()
}
