use std::{
    env,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, ChildStdin, ChildStdout, Command as Process, Stdio},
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

/// The Lean model, running as a separate process.
pub struct Model {
    process: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
}

impl Model {
    /// Starts the model with an empty ledger.
    ///
    /// # Panics
    ///
    /// If the model has not been built. `mise run model:build` builds it.
    pub fn start() -> Self {
        let path = env::var_os("LEDGER_MODEL").map_or_else(
            || {
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../model/.lake/build/bin/ledger-model")
            },
            PathBuf::from,
        );
        let mut process = Process::new(&path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap_or_else(|error| {
                panic!(
                    "cannot start the Lean model at {}: {error}. Run `mise run model:build` first.",
                    path.display()
                )
            });
        let input = process.stdin.take();
        let output = BufReader::new(process.stdout.take().expect("stdout is piped"));
        Self {
            process,
            input,
            output,
        }
    }

    /// Goes back to an empty ledger.
    pub fn reset(&mut self) {
        self.send(&json!("reset"));
    }

    pub fn execute(&mut self, request: &Request) -> Outcome {
        self.send(&request_to_json(request));
        let mut line = String::new();
        self.output
            .read_line(&mut line)
            .expect("the model can be read");
        assert!(!line.is_empty(), "the model stopped at {request:?}");
        let reply = serde_json::from_str(&line).expect("the model replies with JSON");
        outcome_from_json(&reply).unwrap_or_else(|| panic!("unexpected model reply: {line}"))
    }

    fn send(&mut self, message: &Value) {
        let input = self.input.as_mut().expect("stdin is open until drop");
        writeln!(input, "{message}").expect("the model accepts input");
    }
}

impl Drop for Model {
    fn drop(&mut self) {
        // The model exits at the end of its input.
        drop(self.input.take());
        let _ = self.process.wait();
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
