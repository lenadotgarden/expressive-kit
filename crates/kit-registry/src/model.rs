//! DTO declaration helpers.

/// Declares serialisable DTOs (structs or enums) with the standard derives plus the optional
/// `schemars` / `utoipa` derives behind the **calling crate's** cargo features of the same names.
///
/// The calling crate needs `serde`, and (optionally) `schemars`/`utoipa` dependencies and features,
/// exactly like `lilac-core` had:
///
/// ```ignore
/// kit_registry::model! {
///     /// Input of `counter_incr`.
///     pub struct IncrIn { pub counter_id: Id, #[serde(default)] pub by: Option<i64> }
/// }
/// ```
#[macro_export]
macro_rules! model {
    ($($(#[$m:meta])* $vis:vis $kw:ident $name:ident $body:tt)*) => {$(
        #[derive(Debug, Clone, PartialEq, ::serde::Serialize, ::serde::Deserialize)]
        #[cfg_attr(feature = "schemars", derive(::schemars::JsonSchema))]
        #[cfg_attr(feature = "openapi", derive(::utoipa::ToSchema))]
        $(#[$m])*
        $vis $kw $name $body
    )*};
}
