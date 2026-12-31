//! Writing types that have a map of other fields next to their own.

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

pub(crate) use unique_fields;
