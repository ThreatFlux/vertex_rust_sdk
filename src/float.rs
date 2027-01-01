//! Reading floats, which Google APIs write as strings when they are not finite.

use serde::{Deserialize, Deserializer};

#[derive(Deserialize)]
#[serde(untagged)]
enum Float {
    Number(f64),
    Text(String),
}

impl Float {
    fn value<E: serde::de::Error>(self) -> Result<f64, E> {
        match self {
            Self::Number(number) => Ok(number),
            // `NaN`, `Infinity` and `-Infinity` parse as such.
            Self::Text(text) => text.parse().map_err(E::custom),
        }
    }
}

pub fn optional<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<f64>, D::Error> {
    Option::<Float>::deserialize(deserializer)?.map(Float::value).transpose()
}

pub fn required<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
    Float::deserialize(deserializer)?.value()
}

#[allow(clippy::cast_possible_truncation, reason = "The API type is a 32-bit float")]
pub fn single<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f32, D::Error> {
    Ok(required(deserializer)? as f32)
}

#[cfg(test)]
mod tests {
    use crate::types::Candidate;

    #[test]
    fn log_probabilities_can_be_infinite() {
        let candidate: Candidate = serde_json::from_value(serde_json::json!({
            "content": {"role": "model", "parts": [{"text": "Hi"}]},
            "avgLogprobs": "-Infinity",
            "logprobsResult": {
                "chosenCandidates": [{"token": "Hi", "tokenId": 1, "logProbability": "NaN"}]
            }
        }))
        .unwrap();
        assert_eq!(candidate.avg_logprobs, Some(f64::NEG_INFINITY));
        let logprobs = candidate.logprobs_result.unwrap();
        assert!(logprobs.chosen_candidates[0].log_probability.is_nan());
    }
}
