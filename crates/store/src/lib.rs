//! Keeps the ledger in SQLite.
//!
//! The rules live in `ledger-core`. This crate loads what one request needs,
//! asks the core, and saves the answer, all in one transaction.

mod error;
mod load;
mod save;

use std::{
    fs::OpenOptions,
    io::ErrorKind,
    path::Path,
    sync::{Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};

use ledger_core::{Account, AccountId, Actor, Decision, Request, TransferId, decide};
use rusqlite::{Connection, ErrorCode, TransactionBehavior};

pub use error::{ExecuteError, StoreError};

const MIGRATIONS: [&str; 2] = [
    include_str!("../migrations/0001_ledger.sql"),
    include_str!("../migrations/0002_tokens.sql"),
];

/// The SHA-256 hash of an API token.
pub type TokenHash = [u8; 32];

/// One line of an account's history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub transfer: TransferId,
    /// Negative when money left the account.
    pub amount: i64,
    /// The transfer that this one undoes, if any.
    pub reverses: Option<TransferId>,
}

/// Marks a SQLite file as a ledger. The bytes spell `LEDG`.
const APPLICATION_ID: i32 = 0x4C45_4447;

/// How long to wait while another process writes to the same file.
const PATIENCE: Duration = Duration::from_secs(5);

/// A ledger in a SQLite file. Calls block, so async code must not make them
/// directly.
pub struct Store {
    writer: Mutex<Connection>,
    /// Separate, so that a write that waits for its turn does not stop reads.
    reader: Mutex<Connection>,
}

impl Store {
    /// Opens the file, creating it or updating its tables when needed.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        create_private_file(path)?;
        let mut writer = connect(path)?;
        migrate(&mut writer)?;
        use_wal(&writer)?;
        // An accepted request must survive a power cut.
        writer.pragma_update(None, "synchronous", "full")?;
        let reader = connect(path)?;
        reader.pragma_update(None, "query_only", true)?;
        Ok(Self {
            writer: Mutex::new(writer),
            reader: Mutex::new(reader),
        })
    }

    /// Runs one request. An accepted one is on disk when this returns.
    pub fn execute(&self, request: &Request) -> Result<Decision, ExecuteError> {
        with(&self.writer, |connection| {
            // Taking the write lock before reading means that no other process
            // can change what the decision is based on.
            let transaction = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(StoreError::from)?;
            let mut state = load::state_for(&transaction, request)?;
            let decision = decide(&state, request)?;
            if let Decision::New(event) = &decision {
                state.apply(request, event);
                save::event(&transaction, &state, request, event)?;
                transaction.commit().map_err(StoreError::from)?;
            }
            Ok(decision)
        })
    }

    pub fn account(&self, id: AccountId) -> Result<Option<Account>, StoreError> {
        with(&self.reader, |connection| load::account(connection, id))
    }

    /// An account's entries in order, starting after the given transfer.
    pub fn entries(
        &self,
        account: AccountId,
        after: Option<TransferId>,
        limit: u32,
    ) -> Result<Vec<Entry>, StoreError> {
        with(&self.reader, |connection| {
            load::entries(connection, account, after, limit)
        })
    }

    /// Lets whoever holds the token act as `actor`.
    pub fn add_token(&self, hash: &TokenHash, actor: Actor) -> Result<(), StoreError> {
        with(&self.writer, |connection| {
            save::token(connection, hash, actor)
        })
    }

    pub fn actor_for_token(&self, hash: &TokenHash) -> Result<Option<Actor>, StoreError> {
        with(&self.reader, |connection| {
            load::actor_for_token(connection, hash)
        })
    }
}

fn with<T>(connection: &Mutex<Connection>, run: impl FnOnce(&mut Connection) -> T) -> T {
    // After a panic the connection is still usable, because dropping the
    // transaction rolled it back.
    let mut connection = connection.lock().unwrap_or_else(PoisonError::into_inner);
    run(&mut connection)
}

/// Creates the file if it is missing, for its owner only. SQLite gives its
/// other files the same permissions.
fn create_private_file(path: &Path) -> Result<(), StoreError> {
    let mut options = OpenOptions::new();
    options.append(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    match options.open(path) {
        Err(error) if error.kind() != ErrorKind::AlreadyExists => Err(error.into()),
        _ => Ok(()),
    }
}

fn connect(path: &Path) -> Result<Connection, StoreError> {
    let connection = Connection::open(path)?;
    connection.busy_timeout(PATIENCE)?;
    connection.pragma_update(None, "foreign_keys", true)?;
    Ok(connection)
}

/// Lets reads go on during a write.
fn use_wal(connection: &Connection) -> Result<(), StoreError> {
    // SQLite does not always wait for other processes here, so this does.
    let start = Instant::now();
    loop {
        match connection.pragma_update(None, "journal_mode", "wal") {
            Err(error)
                if error.sqlite_error_code() == Some(ErrorCode::DatabaseBusy)
                    && start.elapsed() < PATIENCE =>
            {
                thread::sleep(Duration::from_millis(20));
            }
            result => return Ok(result?),
        }
    }
}

fn migrate(connection: &mut Connection) -> Result<(), StoreError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let application: i32 =
        transaction.pragma_query_value(None, "application_id", |row| row.get(0))?;
    if application != APPLICATION_ID {
        let tables: u32 =
            transaction.query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))?;
        if application != 0 || tables > 0 {
            return Err(StoreError::NotALedger);
        }
        transaction.pragma_update(None, "application_id", APPLICATION_ID)?;
    }
    let version: u32 = transaction.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let pending = MIGRATIONS
        .get(version as usize..)
        .ok_or(StoreError::NewerFile)?;
    for migration in pending {
        transaction.execute_batch(migration)?;
    }
    transaction.pragma_update(None, "user_version", MIGRATIONS.len() as u32)?;
    transaction.commit()?;
    Ok(())
}
