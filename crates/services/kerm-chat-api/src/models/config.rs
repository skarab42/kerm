//! Client configuration (`GET /api/v4/config/client?format=old`) models.

use serde::{Deserialize, Deserializer};

/// Public workspace client configuration returned by `GET /api/v4/config/client?format=old`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct ClientConfig {
    /// Maximum allowed post length in Unicode characters (`MaxPostSize`).
    #[serde(
        default,
        rename = "MaxPostSize",
        deserialize_with = "deserialize_optional_positive_usize"
    )]
    pub max_post_size: Option<usize>,
}

fn deserialize_optional_positive_usize<'de, D>(deserializer: D) -> Result<Option<usize>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(raw.and_then(parse_positive_usize))
}

fn parse_positive_usize(value: serde_json::Value) -> Option<usize> {
    match value {
        serde_json::Value::String(raw) => parse_positive_str(&raw),
        serde_json::Value::Number(num) => parse_positive_num(&num),
        serde_json::Value::Null => None,
        other => {
            tracing::debug!(raw = %other, "ignoring unexpected MaxPostSize JSON value");
            None
        }
    }
}

fn parse_positive_str(raw: &str) -> Option<usize> {
    match raw.trim().parse::<usize>() {
        Ok(n) if n > 0 => Some(n),
        Ok(_) => {
            tracing::debug!(raw, "ignoring non-positive MaxPostSize string");
            None
        }
        Err(err) => {
            tracing::debug!(raw, error = %err, "ignoring invalid MaxPostSize string");
            None
        }
    }
}

fn parse_positive_num(num: &serde_json::Number) -> Option<usize> {
    let Some(n) = num.as_u64() else {
        tracing::debug!(raw = %num, "ignoring negative or non-integer MaxPostSize number");
        return None;
    };
    match usize::try_from(n) {
        Ok(v) if v > 0 => Some(v),
        Ok(_) => {
            tracing::debug!(raw = %num, "ignoring non-positive MaxPostSize number");
            None
        }
        Err(err) => {
            tracing::debug!(raw = %num, error = %err, "ignoring out-of-range MaxPostSize");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ClientConfig;

    #[test]
    fn deserializes_max_post_size_from_string_and_integer() -> Result<(), serde_json::Error> {
        let from_str: ClientConfig = serde_json::from_str(r#"{"MaxPostSize":"16383"}"#)?;
        assert_eq!(from_str.max_post_size, Some(16_383));

        let from_padded_str: ClientConfig = serde_json::from_str(r#"{"MaxPostSize":" 4000 "}"#)?;
        assert_eq!(from_padded_str.max_post_size, Some(4_000));

        let from_int: ClientConfig = serde_json::from_str(r#"{"MaxPostSize":8192}"#)?;
        assert_eq!(from_int.max_post_size, Some(8_192));
        Ok(())
    }

    #[test]
    fn rejects_missing_null_zero_negative_and_invalid_max_post_size()
    -> Result<(), serde_json::Error> {
        let cases = [
            r"{}",
            r#"{"MaxPostSize":null}"#,
            r#"{"MaxPostSize":""}"#,
            r#"{"MaxPostSize":"0"}"#,
            r#"{"MaxPostSize":0}"#,
            r#"{"MaxPostSize":"-1"}"#,
            r#"{"MaxPostSize":-100}"#,
            r#"{"MaxPostSize":"not-a-number"}"#,
            r#"{"MaxPostSize":12.5}"#,
            r#"{"MaxPostSize":true}"#,
        ];
        for raw in cases {
            let cfg: ClientConfig = serde_json::from_str(raw)?;
            assert_eq!(cfg.max_post_size, None, "expected None for {raw}");
        }
        Ok(())
    }
}
