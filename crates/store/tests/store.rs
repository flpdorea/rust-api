//! Tests the store through its public interface, with a real file.

#![allow(clippy::unwrap_used)] // Clippy sees the helpers here as normal code.

use std::{
    collections::BTreeMap,
    path::Path,
    thread,
    time::{Duration, Instant},
};

use ledger_core::{
    AccountId, Actor, Command, Currency, Decision, Error, IdempotencyKey, OperatorId, Request,
    RequestedKind, State, TransferId, UserId, execute,
};
use ledger_store::{Entry, ExecuteError, Store, StoreError};
use ledger_testkit::{config, requests};
use proptest::prelude::*;
use rusqlite::{Connection, types::Value};
use tempfile::TempDir;

const BANK: Actor = Actor::Operator(OperatorId(0));
const ANA: Actor = Actor::User(UserId(1));
const BOB: Actor = Actor::User(UserId(2));

fn request(actor: Actor, key: &str, command: Command) -> Request {
    let key = IdempotencyKey::parse(key).unwrap();
    Request {
        actor,
        key,
        command,
    }
}

fn open(kind: RequestedKind) -> Command {
    let currency = Currency::parse("EUR").unwrap();
    Command::OpenAccount { kind, currency }
}

fn send(source: u32, destination: u32, amount: i64) -> Command {
    Command::PostTransfer {
        source: AccountId(source),
        destination: AccountId(destination),
        amount,
    }
}

/// Account 0 is the bank's, 1 is Ana's with 100, 2 is Bob's.
fn setup(store: &Store) {
    for (key, actor, command) in [
        ("1", BANK, open(RequestedKind::System)),
        ("2", ANA, open(RequestedKind::Customer)),
        ("3", BOB, open(RequestedKind::Customer)),
        ("4", BANK, send(0, 1, 100)),
    ] {
        store.execute(&request(actor, key, command)).unwrap();
    }
}

fn balance(store: &Store, id: u32) -> i64 {
    store.account(AccountId(id)).unwrap().unwrap().balance
}

/// Every row of every table.
fn dump(path: &Path) -> BTreeMap<&'static str, Vec<Vec<Value>>> {
    let connection = Connection::open(path).unwrap();
    ["accounts", "transfers", "entries", "requests"]
        .into_iter()
        .map(|table| {
            let mut statement = connection
                .prepare(&format!("SELECT * FROM {table}"))
                .unwrap();
            let columns = statement.column_count();
            let rows = statement
                .query_map([], |row| (0..columns).map(|i| row.get(i)).collect())
                .unwrap();
            (table, rows.collect::<Result<_, _>>().unwrap())
        })
        .collect()
}

#[test]
fn accepted_commands_survive_a_reopen() {
    let folder = TempDir::new().unwrap();
    let path = folder.path().join("ledger.db");
    let payment = request(ANA, "pay", send(1, 2, 30));

    let store = Store::open(&path).unwrap();
    setup(&store);
    let Decision::New(event) = store.execute(&payment).unwrap() else {
        panic!("the first request is new");
    };
    drop(store);

    let store = Store::open(&path).unwrap();
    assert_eq!([0, 1, 2].map(|id| balance(&store, id)), [-100, 70, 30]);
    assert_eq!(store.execute(&payment).unwrap(), Decision::Replay(event));
    assert_eq!([0, 1, 2].map(|id| balance(&store, id)), [-100, 70, 30]);
}

#[test]
fn rejected_commands_write_nothing() {
    let folder = TempDir::new().unwrap();
    let path = folder.path().join("ledger.db");
    let store = Store::open(&path).unwrap();
    setup(&store);
    let before = dump(&path);

    let rejected = request(ANA, "too-much", send(1, 2, 101));
    let result = store.execute(&rejected);
    assert!(matches!(
        result,
        Err(ExecuteError::Rejected(Error::InsufficientFunds))
    ));
    assert_eq!(dump(&path), before);

    // The key was not used up.
    let accepted = request(ANA, "too-much", send(1, 2, 100));
    assert!(matches!(store.execute(&accepted), Ok(Decision::New(_))));
}

#[test]
fn entries_are_paged_in_order() {
    let folder = TempDir::new().unwrap();
    let store = Store::open(&folder.path().join("ledger.db")).unwrap();
    setup(&store);
    let undo = Command::ReverseTransfer {
        transfer: TransferId(1),
    };
    store.execute(&request(ANA, "5", send(1, 2, 30))).unwrap();
    store.execute(&request(BANK, "6", undo)).unwrap();

    let entry = |transfer, amount, reverses: Option<u32>| Entry {
        transfer: TransferId(transfer),
        amount,
        reverses: reverses.map(TransferId),
    };
    let all = [
        entry(0, 100, None),
        entry(1, -30, None),
        entry(2, 30, Some(1)),
    ];
    let ana = AccountId(1);
    assert_eq!(store.entries(ana, None, 10).unwrap(), all);
    assert_eq!(store.entries(ana, None, 2).unwrap(), all[..2]);
    assert_eq!(
        store.entries(ana, Some(TransferId(1)), 10).unwrap(),
        all[2..]
    );
    assert_eq!(store.entries(AccountId(9), None, 10).unwrap(), []);
}

#[test]
fn history_cannot_be_changed() {
    let folder = TempDir::new().unwrap();
    let path = folder.path().join("ledger.db");
    setup(&Store::open(&path).unwrap());
    let connection = Connection::open(&path).unwrap();
    for change in [
        "UPDATE entries SET amount = 1",
        "DELETE FROM entries",
        "UPDATE transfers SET reverses = NULL",
        "DELETE FROM transfers",
    ] {
        assert!(connection.execute(change, []).is_err(), "{change}");
    }
}

#[test]
fn a_file_from_a_newer_version_is_refused() {
    let folder = TempDir::new().unwrap();
    let path = folder.path().join("ledger.db");
    drop(Store::open(&path).unwrap());
    let connection = Connection::open(&path).unwrap();
    connection.pragma_update(None, "user_version", 99).unwrap();
    assert!(matches!(Store::open(&path), Err(StoreError::NewerFile)));
}

#[test]
fn a_file_of_another_program_is_left_alone() {
    let folder = TempDir::new().unwrap();
    let path = folder.path().join("other.db");
    let other = Connection::open(&path).unwrap();
    other.execute("CREATE TABLE notes (text)", []).unwrap();
    assert!(matches!(Store::open(&path), Err(StoreError::NotALedger)));
    let tables = "SELECT count(*) FROM sqlite_schema";
    let count: u32 = other.query_row(tables, [], |row| row.get(0)).unwrap();
    assert_eq!(count, 1);
}

#[cfg(unix)]
#[test]
fn only_the_owner_can_read_the_files() {
    use std::os::unix::fs::PermissionsExt;

    let folder = TempDir::new().unwrap();
    let store = Store::open(&folder.path().join("ledger.db")).unwrap();
    setup(&store);
    let mut files = 0;
    for file in folder.path().read_dir().unwrap() {
        let mode = file.unwrap().metadata().unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        files += 1;
    }
    assert_eq!(files, 3, "the ledger, its log and its shared memory");
}

#[test]
fn reads_do_not_wait_for_a_blocked_write() {
    let folder = TempDir::new().unwrap();
    let path = folder.path().join("ledger.db");
    let store = Store::open(&path).unwrap();
    setup(&store);
    let other = Connection::open(&path).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    thread::scope(|scope| {
        let write = scope.spawn(|| store.execute(&request(ANA, "pay", send(1, 2, 30))));
        thread::sleep(Duration::from_millis(200));
        let start = Instant::now();
        assert_eq!(balance(&store, 1), 100);
        assert!(start.elapsed() < Duration::from_secs(1));
        assert!(!write.is_finished(), "the write should still wait");
        other.execute_batch("ROLLBACK").unwrap();
        assert!(matches!(write.join().unwrap(), Ok(Decision::New(_))));
    });
    assert_eq!(balance(&store, 1), 70);
}

/// Each store has its own connections, like a separate server process.
#[test]
fn stores_on_the_same_file_take_turns() {
    let folder = TempDir::new().unwrap();
    let path = folder.path().join("ledger.db");
    setup(&Store::open(&path).unwrap());
    let accepted: usize = thread::scope(|scope| {
        let workers: Vec<_> = (0..4)
            .map(|worker| {
                let path = &path;
                scope.spawn(move || {
                    let store = Store::open(path).unwrap();
                    let pay = |number| {
                        let key = format!("{worker}-{number}");
                        match store.execute(&request(ANA, &key, send(1, 2, 3))) {
                            Ok(_) => 1,
                            Err(ExecuteError::Rejected(Error::InsufficientFunds)) => 0,
                            Err(error) => panic!("{error}"),
                        }
                    };
                    (0..20).map(pay).sum::<usize>()
                })
            })
            .collect();
        workers
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .sum()
    });
    assert_eq!(accepted, 33, "100 pays for 33 transfers of 3");
    let store = Store::open(&path).unwrap();
    assert_eq!([0, 1, 2].map(|id| balance(&store, id)), [-100, 1, 99]);
}

proptest! {
    #![proptest_config(config(48))]

    /// The store loads only part of the ledger for each request, so it could
    /// decide differently from the core with everything in memory.
    #[test]
    fn store_agrees_with_the_core(requests in requests()) {
        let folder = TempDir::new().unwrap();
        let path = folder.path().join("ledger.db");
        let store = Store::open(&path).unwrap();
        let mut state = State::default();
        for request in &requests {
            let expected = execute(&mut state, request);
            let actual = match store.execute(request) {
                Ok(Decision::New(event) | Decision::Replay(event)) => Ok(event),
                Err(ExecuteError::Rejected(error)) => Err(error),
                Err(ExecuteError::Store(error)) => panic!("{error}"),
            };
            prop_assert_eq!(actual, expected);
        }
        for (id, account) in &state.accounts {
            prop_assert_eq!(store.account(*id).unwrap(), Some(account.clone()));
            let entries = store.entries(*id, None, u32::MAX).unwrap();
            let sum: i128 = entries.iter().map(|entry| i128::from(entry.amount)).sum();
            prop_assert_eq!(sum, i128::from(account.balance));
        }
        let rows = dump(&path);
        prop_assert_eq!(rows["accounts"].len(), state.accounts.len());
        prop_assert_eq!(rows["transfers"].len(), state.transfers.len());
        prop_assert_eq!(rows["requests"].len(), state.records.len());
    }
}
