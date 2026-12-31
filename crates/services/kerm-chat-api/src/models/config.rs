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
    /// Whether the workspace exposes the authenticated external image proxy (`HasImageProxy`).
    #[serde(
        default,
        rename = "HasImageProxy",
        deserialize_with = "deserialize_tolerant_bool"
    )]
    pub has_image_proxy: bool,
}

fn deserialize_tolerant_bool<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(Option::<serde_json::Value>::deserialize(d)?.is_some_and(parse_tolerant_bool))
}

fn parse_tolerant_bool(value: serde_json::Value) -> bool {
    match value {
        serde_json::Value::Bool(flag) => flag,
        serde_json::Value::Number(num) => match num.as_u64() {
            Some(1) => true,
            Some(0) => false,
            _ => {
                tracing::debug!(raw = %num, "ignoring unexpected HasImageProxy JSON number");
                false
            }
        },
        serde_json::Value::String(raw) => {
            let trimmed = raw.trim();
            if trimmed.eq_ignore_ascii_case("true") || trimmed == "1" {
                true
            } else if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("false") || trimmed == "0"
            {
                false
            } else {
                tracing::debug!(raw, "ignoring unexpected HasImageProxy string");
                false
            }
        }
        serde_json::Value::Null => false,
        other => {
            tracing::debug!(raw = %other, "ignoring unexpected HasImageProxy JSON value");
            false
        }
    }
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

    #[test]
    fn deserializes_has_image_proxy_variants() -> Result<(), serde_json::Error> {
        let truthy = [
            r#"{"HasImageProxy":"true"}"#,
            r#"{"HasImageProxy":" TRUE "}"#,
            r#"{"HasImageProxy":"1"}"#,
            r#"{"HasImageProxy":true}"#,
            r#"{"HasImageProxy":1}"#,
        ];
        for raw in truthy {
            let cfg: ClientConfig = serde_json::from_str(raw)?;
            assert!(cfg.has_image_proxy, "expected true for {raw}");
        }

        let falsy = [
            r"{}",
            r#"{"HasImageProxy":null}"#,
            r#"{"HasImageProxy":""}"#,
            r#"{"HasImageProxy":"false"}"#,
            r#"{"HasImageProxy":"FALSE"}"#,
            r#"{"HasImageProxy":"0"}"#,
            r#"{"HasImageProxy":false}"#,
            r#"{"HasImageProxy":0}"#,
            r#"{"HasImageProxy":2}"#,
            r#"{"HasImageProxy":"yes"}"#,
            r#"{"HasImageProxy":[]}"#,
        ];
        for raw in falsy {
            let cfg: ClientConfig = serde_json::from_str(raw)?;
            assert!(!cfg.has_image_proxy, "expected false for {raw}");
        }
        Ok(())
    }
}
