//! Internal macros.

/// `ToSchema` for a type that serialises as a plain string with a documented format.
#[cfg(feature = "openapi")]
macro_rules! string_schema {
    ($ty:ty, $name:literal, $desc:literal, $format:expr) => {
        impl utoipa::PartialSchema for $ty {
            fn schema() -> utoipa::openapi::RefOr<utoipa::openapi::schema::Schema> {
                utoipa::openapi::schema::ObjectBuilder::new()
                    .schema_type(utoipa::openapi::schema::Type::String)
                    .format($format)
                    .description(Some($desc))
                    .into()
            }
        }
        impl utoipa::ToSchema for $ty {
            fn name() -> std::borrow::Cow<'static, str> {
                $name.into()
            }
        }
    };
}
