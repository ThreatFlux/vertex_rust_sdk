//! Reading `int64` values, which Google APIs write as JSON strings.

use serde::{Deserialize, Deserializer};

#[derive(Deserialize)]
#[serde(untagged)]
enum Int64 {
    Number(i64),
    Text(String),
}

impl Int64 {
    fn value<E: serde::de::Error>(self) -> Result<i64, E> {
        match self {
            Self::Number(number) => Ok(number),
            Self::Text(text) => text.parse().map_err(E::custom),
        }
    }
}

pub fn number<'de, D: Deserializer<'de>>(deserializer: D) -> Result<i64, D::Error> {
    Int64::deserialize(deserializer)?.value()
}

pub fn option<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<i64>, D::Error> {
    Option::<Int64>::deserialize(deserializer)?.map(Int64::value).transpose()
}

/// Read a double, which may arrive as an `int64` string or as `"NaN"`.
pub fn float<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Float {
        Number(f64),
        Text(String),
    }

    match Float::deserialize(deserializer)? {
        Float::Number(number) => Ok(number),
        Float::Text(text) => text.parse().map_err(serde::de::Error::custom),
    }
}

pub fn list<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<i64>, D::Error> {
    Vec::<Int64>::deserialize(deserializer)?.into_iter().map(Int64::value).collect()
}
