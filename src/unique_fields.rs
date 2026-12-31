//! Types that have a map of other fields next to their own.

use serde::{de::DeserializeOwned, Serialize};
use serde_json::{Map, Value};
use std::fmt;

/// Define a type and a private copy of it that derives one of serde's traits.
///
/// The type implements this trait by hand and uses the derived form of its copy.
/// `#[serde(remote = "Self")]` would do without a copy, but adds the derived form
/// to the type as a public function, which callers then get instead of the trait.
macro_rules! private_json {
    (
        $(#[$shared:meta])*
        $copy:ident: $trait:ident as $path:literal;

        $(#[$meta:meta])*
        pub $kind:ident $name:ident { $($body:tt)* }
    ) => {
        $(#[$meta])*
        $(#[$shared])*
        pub $kind $name { $($body)* }

        #[derive($trait)]
        #[serde(remote = $path)]
        $(#[$shared])*
        #[allow(dead_code, clippy::struct_excessive_bools)]
        $kind $copy { $($body)* }
    };
}

/// Implement `Serialize` for a type whose last field is a flattened map.
///
/// The map can name a field that the type has too. Each name is written once,
/// and the value in the map wins. The second type is the copy from
/// [`private_json`].
macro_rules! unique_fields {
    ($type:ty, $copy:ident, $map:ident) => {
        impl serde::Serialize for $type {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                if self.$map.is_empty() {
                    return $copy::serialize(self, serializer);
                }
                // A JSON object keeps the last value of a name.
                let fields = $copy::serialize(self, serde_json::value::Serializer)
                    .map_err(serde::ser::Error::custom)?;
                serde::Serialize::serialize(&fields, serializer)
            }
        }
    };
}

/// Move values from a map of other fields to the typed fields of the same names.
///
/// Code that adapts a request reads and changes the typed fields, so it calls
/// this first. A value that its field cannot hold completely stays in the map.
macro_rules! settle_fields {
    ($value:tt.$map:ident, { $($name:literal => $field:ident),+ $(,)? }) => {
        $(if let Some(typed) = $value.$map.get($name).and_then(crate::unique_fields::fitting) {
            $value.$field = typed;
            $value.$map.remove($name);
        })+
    };
}

/// Implement `Debug` for a type with a map of other fields.
///
/// The map can hold a credential, so its values are left out. The compiler
/// asks for every field of the type here.
macro_rules! debug_without_values {
    ($type:ident { $($field:ident),+ $(,)? }, $map:ident) => {
        impl std::fmt::Debug for $type {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                let Self { $($field,)+ $map } = self;
                f.debug_struct(stringify!($type))
                    $(.field(stringify!($field), $field))+
                    .field(stringify!($map), &crate::unique_fields::FieldNames::of($map.keys()))
                    .finish()
            }
        }
    };
}

pub(crate) use {debug_without_values, private_json, settle_fields, unique_fields};

/// Debug output for fields that can hold a credential: their names, without any
/// values.
pub struct FieldNames<'a>(Vec<&'a String>);

impl<'a> FieldNames<'a> {
    pub fn of(names: impl Iterator<Item = &'a String>) -> Self {
        Self(names.collect())
    }

    pub fn of_json(value: &'a Value) -> Self {
        Self::of(value.as_object().into_iter().flat_map(Map::keys))
    }
}

impl fmt::Debug for FieldNames<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.0.iter().map(|name| (name, "[REDACTED]"))).finish()
    }
}

/// The typed form of a value, unless that form would lose something.
pub fn fitting<T: DeserializeOwned + Serialize>(value: &Value) -> Option<T> {
    let typed = T::deserialize(value).ok()?;
    keeps(&serde_json::to_value(&typed).ok()?, value, |_, _, _| false).then_some(typed)
}

/// Whether an object means the same without its field of this name and value.
type CanGo = fn(&Map<String, Value>, &str, &Value) -> bool;

/// Whether `written` says the same as `original`.
///
/// `can_go` tells which fields of an object in the original mean the same when they
/// are left out. Empty fields that are only in `written` say nothing, and typed numbers can
/// have fewer digits.
pub fn keeps(written: &Value, original: &Value, can_go: CanGo) -> bool {
    match (written, original) {
        (Value::Object(written), Value::Object(original)) => {
            let says_nothing = |value: &Value| match value {
                Value::Null => true,
                Value::String(text) => text.is_empty(),
                Value::Array(values) => values.is_empty(),
                Value::Object(fields) => fields.is_empty(),
                _ => false,
            };
            original.iter().all(|(name, value)| {
                written.get(name).map_or_else(
                    || can_go(original, name, value),
                    |written| keeps(written, value, can_go),
                )
            }) && written
                .iter()
                .all(|(name, value)| original.contains_key(name) || says_nothing(value))
        }
        (Value::Array(written), Value::Array(original)) => {
            written.len() == original.len()
                && written
                    .iter()
                    .zip(original)
                    .all(|(written, original)| keeps(written, original, can_go))
        }
        (Value::Number(number), Value::Number(other)) if number.is_f64() => {
            number.as_f64().zip(other.as_f64()).is_some_and(|(number, other)| {
                (number - other).abs() <= number.abs() * f64::from(f32::EPSILON)
            })
        }
        _ => written == original,
    }
}

#[cfg(test)]
mod tests {
    use super::fitting;
    use crate::types::{Content, GenerationConfig, Tool};
    use serde_json::json;

    #[test]
    fn a_value_fits_when_nothing_of_it_is_lost() {
        assert!(fitting::<Vec<Content>>(&json!([{"parts": [{"text": "Hi"}]}])).is_some());
        assert!(fitting::<GenerationConfig>(&json!({"temperature": 0.7})).is_some());
        assert!(fitting::<Option<String>>(&json!(null)).is_some());

        assert!(fitting::<Vec<Content>>(&json!([{"parts": [], "new": 1}])).is_none());
        assert!(fitting::<Vec<Tool>>(&json!([{"googleSearch": {"newOption": true}}])).is_some());
        assert!(fitting::<Vec<Content>>(&json!([{"parts": [], "new": null}])).is_none());
        assert!(fitting::<Vec<Content>>(&json!("Hi")).is_none());
    }
}
