//! Error type with stable machine codes. Shared by the oplog, the registry, the store and the server.

use kit_hlc::Id;

/// Every failure the kit core layers can report. [`CoreError::code`] is stable API: REST maps it to a
/// problem+json `code`, MCP to a tool error code, WASM to the thrown error's `code`.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum CoreError {
    /// The command name is not in the registry.
    #[error("unknown command `{0}`")]
    UnknownCommand(String),
    /// The JSON input did not match the command's input type.
    #[error("invalid input: {0}")]
    BadInput(String),
    /// The input parsed but a value is out of range or inconsistent.
    #[error("invalid value for `{field}`: {message}")]
    Invalid {
        /// Offending field name.
        field: String,
        /// Human readable explanation.
        message: String,
    },
    /// A referenced entity does not exist (or was archived/voided).
    #[error("{kind} `{id}` not found")]
    NotFound {
        /// Entity kind (an app defined noun such as `invoice`).
        kind: &'static str,
        /// Identifier as given by the caller.
        id: String,
    },
    /// The operation is valid but conflicts with current state.
    #[error("conflict: {0}")]
    Conflict(String),
    /// An op id was re-used with different content.
    #[error("op {0} already exists with different content")]
    OpConflict(Id),
    /// An op could not be decoded (bad payload for a known kind, bad envelope).
    #[error("invalid op: {0}")]
    InvalidOp(String),
    /// The caller's scope does not allow this command.
    #[error("command `{command}` requires scope `{required}`")]
    Forbidden {
        /// Command name.
        command: String,
        /// Scope that would be required.
        required: String,
    },
    /// A device tried to append an op of the sealed class (only the server may).
    #[error("sealed op {0} may only be appended by the server")]
    SealedForbidden(Id),
    /// A sealed op does not extend the hash chain (gap, fork, wrong hash).
    #[error("hash chain broken: {0}")]
    ChainBroken(String),
    /// The command is flagged `needs_confirmation` and the caller did not confirm.
    #[error("command `{0}` needs explicit confirmation")]
    ConfirmationRequired(String),
    /// The command requires an `Idempotency-Key` and none was sent.
    #[error("command `{0}` requires an idempotency key")]
    IdempotencyKeyRequired(String),
    /// A data file or invariant of the app is broken (should never happen; guarded by tests).
    #[error("internal error: {0}")]
    Internal(String),
}

impl CoreError {
    /// Stable machine code, `snake_case`.
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnknownCommand(_) => "unknown_command",
            Self::BadInput(_) => "bad_input",
            Self::Invalid { .. } => "invalid_value",
            Self::NotFound { .. } => "not_found",
            Self::Conflict(_) => "conflict",
            Self::OpConflict(_) => "op_conflict",
            Self::InvalidOp(_) => "invalid_op",
            Self::Forbidden { .. } => "forbidden",
            Self::SealedForbidden(_) => "sealed_forbidden",
            Self::ChainBroken(_) => "chain_broken",
            Self::ConfirmationRequired(_) => "confirmation_required",
            Self::IdempotencyKeyRequired(_) => "idempotency_key_required",
            Self::Internal(_) => "internal",
        }
    }

    /// Suggested HTTP status for REST adapters.
    pub fn http_status(&self) -> u16 {
        match self {
            Self::UnknownCommand(_) | Self::NotFound { .. } => 404,
            Self::BadInput(_) | Self::Invalid { .. } | Self::InvalidOp(_) => 422,
            Self::Conflict(_) | Self::OpConflict(_) | Self::ChainBroken(_) => 409,
            Self::Forbidden { .. } | Self::SealedForbidden(_) => 403,
            Self::ConfirmationRequired(_) => 428,
            Self::IdempotencyKeyRequired(_) => 400,
            Self::Internal(_) => 500,
        }
    }

    /// Shorthand for [`CoreError::Invalid`].
    pub fn invalid(field: &str, message: impl Into<String>) -> Self {
        Self::Invalid {
            field: field.to_owned(),
            message: message.into(),
        }
    }

    /// Shorthand for [`CoreError::NotFound`].
    pub fn not_found(kind: &'static str, id: impl ToString) -> Self {
        Self::NotFound {
            kind,
            id: id.to_string(),
        }
    }
}

/// Crate-wide result alias.
pub type Result<T> = std::result::Result<T, CoreError>;
