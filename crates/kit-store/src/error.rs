//! Store error type.

/// Everything the store can fail with.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Underlying SQLite failure.
    #[error("sqlite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// A schema migration failed.
    #[error("migration: {0}")]
    Migration(#[from] rusqlite_migration::Error),
    /// Filesystem failure (creating the data directory, backups).
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    /// `PRAGMA quick_check` (or a similar check) reported damage.
    #[error("database integrity check failed: {0}")]
    Integrity(String),
    /// A stored row could not be decoded back into an op.
    #[error("corrupt row for op {id}: {reason}")]
    Corrupt {
        /// Op id of the offending row.
        id: String,
        /// What was wrong.
        reason: String,
    },
    /// A row does not exist.
    #[error("{0} not found")]
    NotFound(&'static str),
    /// The target of a backup already exists.
    #[error("refusing to overwrite existing file {0}")]
    Exists(String),
    /// Invalid argument (for example an unknown scope string).
    #[error("invalid argument: {0}")]
    Invalid(String),
    /// A confirmation could not be consumed (see [`crate::ConfirmError`]).
    #[error("{0}")]
    Confirmation(#[from] crate::confirm::ConfirmError),
}

/// Result alias.
pub type Result<T> = std::result::Result<T, Error>;
