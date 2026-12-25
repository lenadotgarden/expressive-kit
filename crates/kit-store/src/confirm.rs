//! Confirmations: the stored half of a two-phase action.
//!
//! A *prepare* command computes a preview and stores a [`Confirmation`] (the command that may consume it, the
//! hash of the prepared input, the input itself and the preview). The *commit* command later consumes it:
//! exactly once, before it expires, for the command it was made for, and only if the input still hashes the same.
//! The store enforces all four in one SQL statement per check, so two racing commits cannot both succeed.

use crate::error::{Error, Result};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;

/// Default lifetime of a confirmation: ten minutes.
pub const CONFIRMATION_TTL_MS: i64 = 10 * 60 * 1000;

/// A stored confirmation.
#[derive(Debug, Clone, PartialEq)]
pub struct Confirmation {
    /// Opaque id handed to the caller (`confirmation_id`).
    pub id: String,
    /// The commit command that may consume it.
    pub command: String,
    /// Hash of the prepared input (see `kit_server::app::request_hash`).
    pub input_hash: String,
    /// The prepared input.
    pub input: Value,
    /// The preview that was shown (what the human approved).
    pub preview: Value,
    /// Token that prepared it.
    pub token_id: i64,
    /// Creation time (ms).
    pub created_at: i64,
    /// Expiry (ms).
    pub expires_at: i64,
    /// When it was consumed (ms), if it was.
    pub consumed_at: Option<i64>,
}

/// What to store for a new confirmation.
#[derive(Debug, Clone)]
pub struct NewConfirmation {
    /// Fresh opaque id.
    pub id: String,
    /// The commit command that may consume it.
    pub command: String,
    /// Hash of the prepared input.
    pub input_hash: String,
    /// The prepared input.
    pub input: Value,
    /// The preview.
    pub preview: Value,
    /// Preparing token.
    pub token_id: i64,
    /// Now (ms).
    pub now: i64,
    /// Lifetime (ms), normally [`CONFIRMATION_TTL_MS`].
    pub ttl_ms: i64,
}

/// Why a confirmation could not be consumed. Each variant has a stable code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ConfirmError {
    /// No such confirmation (or it belongs to another command).
    #[error("confirmation not found")]
    NotFound,
    /// Past its expiry.
    #[error("confirmation expired")]
    Expired,
    /// Already used.
    #[error("confirmation already consumed")]
    Consumed,
    /// The input differs from the one that was prepared.
    #[error("the input changed since it was prepared")]
    Mismatch,
}

impl ConfirmError {
    /// Stable machine code.
    pub fn code(self) -> &'static str {
        match self {
            ConfirmError::NotFound => "confirmation_not_found",
            ConfirmError::Expired => "confirmation_expired",
            ConfirmError::Consumed => "confirmation_consumed",
            ConfirmError::Mismatch => "confirmation_mismatch",
        }
    }
}

/// Storage of confirmations. Implemented by [`crate::Store`]; the trait is the seam for fakes.
pub trait ConfirmationStore {
    /// Store a new confirmation.
    fn create(&self, new: &NewConfirmation) -> Result<Confirmation>;
    /// Read one without consuming it.
    fn peek(&self, id: &str) -> Result<Option<Confirmation>>;
    /// Consume it: single use, within its lifetime, for `command`, and (when `input_hash` is given) only if the
    /// hash equals the prepared one. A failed check consumes nothing.
    fn consume(
        &self,
        id: &str,
        command: &str,
        input_hash: Option<&str>,
        now: i64,
    ) -> Result<Confirmation>;
    /// Delete confirmations that expired before `before` (ms); returns how many.
    fn purge(&self, before: i64) -> Result<usize>;
}

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<(Confirmation, String, String)> {
    let input: String = r.get(4)?;
    let preview: String = r.get(5)?;
    Ok((
        Confirmation {
            id: r.get(0)?,
            command: r.get(1)?,
            input_hash: r.get(2)?,
            input: Value::Null,
            preview: Value::Null,
            token_id: r.get(6)?,
            created_at: r.get(7)?,
            expires_at: r.get(8)?,
            consumed_at: r.get(9)?,
        },
        input,
        preview,
    ))
}

const COLS: &str =
    "id, command, input_hash, '', input, preview, token_id, created_at, expires_at, consumed_at";

fn decode((mut c, input, preview): (Confirmation, String, String)) -> Result<Confirmation> {
    c.input = serde_json::from_str(&input).map_err(|e| Error::Invalid(e.to_string()))?;
    c.preview = serde_json::from_str(&preview).map_err(|e| Error::Invalid(e.to_string()))?;
    Ok(c)
}

pub(crate) fn create(c: &Connection, n: &NewConfirmation) -> Result<Confirmation> {
    c.execute(
        "INSERT INTO confirmations (id, command, input_hash, input, preview, token_id, created_at, expires_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            n.id,
            n.command,
            n.input_hash,
            n.input.to_string(),
            n.preview.to_string(),
            n.token_id,
            n.now,
            n.now + n.ttl_ms
        ],
    )?;
    Ok(Confirmation {
        id: n.id.clone(),
        command: n.command.clone(),
        input_hash: n.input_hash.clone(),
        input: n.input.clone(),
        preview: n.preview.clone(),
        token_id: n.token_id,
        created_at: n.now,
        expires_at: n.now + n.ttl_ms,
        consumed_at: None,
    })
}

pub(crate) fn peek(c: &Connection, id: &str) -> Result<Option<Confirmation>> {
    c.query_row(
        &format!("SELECT {COLS} FROM confirmations WHERE id = ?1"),
        [id],
        row,
    )
    .optional()?
    .map(decode)
    .transpose()
}

pub(crate) fn consume(
    c: &Connection,
    id: &str,
    command: &str,
    input_hash: Option<&str>,
    now: i64,
) -> Result<Confirmation> {
    let Some(found) = peek(c, id)? else {
        return Err(Error::Confirmation(ConfirmError::NotFound));
    };
    if found.command != command {
        // do not reveal that the id exists for another command
        return Err(Error::Confirmation(ConfirmError::NotFound));
    }
    if found.consumed_at.is_some() {
        return Err(Error::Confirmation(ConfirmError::Consumed));
    }
    if found.expires_at <= now {
        return Err(Error::Confirmation(ConfirmError::Expired));
    }
    if let Some(h) = input_hash
        && !crate::tokens::hashes_equal(h, &found.input_hash)
    {
        return Err(Error::Confirmation(ConfirmError::Mismatch));
    }
    let n = c.execute(
        "UPDATE confirmations SET consumed_at = ?2 WHERE id = ?1 AND consumed_at IS NULL AND expires_at > ?2",
        params![id, now],
    )?;
    if n != 1 {
        // lost a race with another consumer between the check and the update
        return Err(Error::Confirmation(ConfirmError::Consumed));
    }
    Ok(Confirmation {
        consumed_at: Some(now),
        ..found
    })
}

pub(crate) fn purge(c: &Connection, before: i64) -> Result<usize> {
    Ok(c.execute("DELETE FROM confirmations WHERE expires_at < ?1", [before])?)
}
