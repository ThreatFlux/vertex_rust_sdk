//! Types that have a map of other fields next to their own.

use serde::{de::DeserializeOwned, Serialize};
use serde_json::Value;

/// Implement serde's traits for a type whose last field is a flattened map.
///
/// The map can name a field that the type has too. Each name is written once,
/// and the value in the map wins. The type derives its form with
/// `#[serde(remote = "Self")]`.
macro_rules! unique_fields {
    ($type:ty, $map:ident) => {
        impl serde::Serialize for $type {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                if self.$map.is_empty() {
                    return Self::serialize(self, serializer);
                }
                // A JSON object keeps the last value of a name.
                let fields = Self::serialize(self, serde_json::value::Serializer)
                    .map_err(serde::ser::Error::custom)?;
                serde::Serialize::serialize(&fields, serializer)
            }
        }

        impl<'de> serde::Deserialize<'de> for $type {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                Self::deserialize(deserializer)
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

pub(crate) use {settle_fields, unique_fields};

/// The typed form of a value, unless that form would lose something.
pub fn fitting<T: DeserializeOwned + Serialize>(value: &Value) -> Option<T> {
    let typed = T::deserialize(value).ok()?;
    keeps(&serde_json::to_value(&typed).ok()?, value).then_some(typed)
}

/// Whether `written` says the same as `original`. Empty fields say nothing, and
/// typed numbers can have fewer digits.
fn keeps(written: &Value, original: &Value) -> bool {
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
                written.get(name).map_or_else(|| value.is_null(), |written| keeps(written, value))
            }) && written
                .iter()
                .all(|(name, value)| original.contains_key(name) || says_nothing(value))
        }
        (Value::Array(written), Value::Array(original)) => {
            written.len() == original.len()
                && written.iter().zip(original).all(|(written, original)| keeps(written, original))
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
        assert!(fitting::<GenerationConfig>(&json!({"temperature": 0.7, "topK": null})).is_some());
        assert!(fitting::<Option<String>>(&json!(null)).is_some());

        assert!(fitting::<Vec<Content>>(&json!([{"parts": [], "new": 1}])).is_none());
        assert!(fitting::<Vec<Tool>>(&json!([{"googleSearch": {"newOption": true}}])).is_none());
        assert!(fitting::<Vec<Content>>(&json!("Hi")).is_none());
    }
}
