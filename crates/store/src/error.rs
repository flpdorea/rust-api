use thiserror::Error;

/// The store itself failed. The request may be tried again.
#[derive(Debug, Error)]
pub enum StoreError {
    #[error("SQLite failed: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("the ledger file is not consistent: {0}")]
    Inconsistent(&'static str),
    #[error("the file is a SQLite database of another program")]
    NotALedger,
    #[error("cannot create the ledger file: {0}")]
    Create(#[from] std::io::Error),
    #[error("the ledger file was written by a newer version of this program")]
    NewerFile,
}

#[derive(Debug, Error)]
pub enum ExecuteError {
    /// The ledger's rules reject the request. Nothing changed.
    #[error("the request was rejected: {0:?}")]
    Rejected(ledger_core::Error),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl From<ledger_core::Error> for ExecuteError {
    fn from(error: ledger_core::Error) -> Self {
        Self::Rejected(error)
    }
}
