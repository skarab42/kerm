//! `serde` deserializers handling Infomaniak PHP/Laravel wire divergences.

use std::{collections::BTreeMap, fmt, marker::PhantomData};

use serde::{
    Deserialize,
    de::{self, Deserializer, MapAccess, SeqAccess, Visitor},
};
use uuid::Uuid;

/// Deserializes a value that may be explicitly `null` into `T::default()` (covers PHP/Laravel
/// sending `null` for array, boolean, and numeric fields).
///
/// # Errors
///
/// Returns a deserialization error if a non-null value fails to deserialize as `T`.
pub fn null_or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

/// Deserializes a JSON object as `Some(T)`, coercing `null` or an empty JSON array `[]`
/// (PHP/Laravel empty-array quirk) to `None` while rejecting non-empty arrays.
///
/// # Errors
///
/// Returns a deserialization error if the value is a non-empty array or an unexpected JSON type.
pub fn optional_empty_array_or_object<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct OptionalEmptyArrayOrObjectVisitor<T> {
        _marker: PhantomData<T>,
    }

    impl<'de, T> Visitor<'de> for OptionalEmptyArrayOrObjectVisitor<T>
    where
        T: Deserialize<'de>,
    {
        type Value = Option<T>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a JSON object, an empty array [], or null")
        }

        fn visit_none<E>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_unit<E>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
        where
            A: SeqAccess<'de>,
        {
            if seq.next_element::<de::IgnoredAny>()?.is_some() {
                return Err(de::Error::custom(
                    "expected an empty array [] or JSON object, got non-empty array",
                ));
            }
            Ok(None)
        }

        fn visit_map<A>(self, map: A) -> Result<Self::Value, A::Error>
        where
            A: MapAccess<'de>,
        {
            T::deserialize(de::value::MapAccessDeserializer::new(map)).map(Some)
        }
    }

    deserializer.deserialize_any(OptionalEmptyArrayOrObjectVisitor {
        _marker: PhantomData,
    })
}

/// Deserializes a JSON object as `T`, coercing `null` or an empty JSON array `[]`
/// (PHP/Laravel empty-array quirk) to `T::default()` while rejecting non-empty arrays.
///
/// # Errors
///
/// Returns a deserialization error if the value is a non-empty array or an unexpected JSON type.
pub fn empty_array_or_object<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    optional_empty_array_or_object(deserializer).map(Option::unwrap_or_default)
}

/// Deserializes a JSON object into a [`BTreeMap`], coercing `null` or an empty JSON array `[]`
/// (PHP/Laravel associative-array quirk) to an empty map while rejecting non-empty arrays.
///
/// # Errors
///
/// Returns a deserialization error if the value is a non-empty array or an unexpected JSON type.
pub fn empty_array_or_map<'de, D, K, V>(deserializer: D) -> Result<BTreeMap<K, V>, D::Error>
where
    D: Deserializer<'de>,
    K: Deserialize<'de> + Ord,
    V: Deserialize<'de>,
{
    empty_array_or_object(deserializer)
}

/// Deserializes a PHP/Laravel boolean field accepting `bool`, `0`, `1`, or `null` (`false`).
///
/// # Errors
///
/// Returns a deserialization error for numbers other than `0` or `1`, or unexpected types.
pub fn php_bool<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(optional_php_bool(deserializer)?.unwrap_or(false))
}

/// Deserializes an optional PHP/Laravel boolean field accepting `bool`, `0`, `1`, or `null`
/// (`None`).
///
/// # Errors
///
/// Returns a deserialization error for numbers other than `0` or `1`, or unexpected types.
pub fn optional_php_bool<'de, D>(deserializer: D) -> Result<Option<bool>, D::Error>
where
    D: Deserializer<'de>,
{
    struct OptionalPhpBoolVisitor;

    impl Visitor<'_> for OptionalPhpBoolVisitor {
        type Value = Option<bool>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a boolean, 0, 1, or null")
        }

        fn visit_bool<E>(self, value: bool) -> Result<Self::Value, E> {
            Ok(Some(value))
        }

        fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            parse_php_int_bool(value).map(Some)
        }

        fn visit_i64<E: de::Error>(self, value: i64) -> Result<Self::Value, E> {
            parse_php_i64_bool(value).map(Some)
        }

        fn visit_none<E>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_unit<E>(self) -> Result<Self::Value, E> {
            Ok(None)
        }
    }

    deserializer.deserialize_any(OptionalPhpBoolVisitor)
}

/// Deserializes kChat's `has_limitation` field, which may be a boolean, `0`/`1`, a PHP limitation
/// timestamp string, or `null`.
///
/// # Errors
///
/// Returns a deserialization error for numbers other than `0` or `1`, or unexpected JSON types.
pub fn has_limitation<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    struct HasLimitationVisitor;

    impl Visitor<'_> for HasLimitationVisitor {
        type Value = bool;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a boolean, 0, 1, string, or null")
        }

        fn visit_bool<E>(self, value: bool) -> Result<Self::Value, E> {
            Ok(value)
        }

        fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            parse_php_int_bool(value)
        }

        fn visit_i64<E: de::Error>(self, value: i64) -> Result<Self::Value, E> {
            parse_php_i64_bool(value)
        }

        fn visit_str<E>(self, value: &str) -> Result<Self::Value, E> {
            let normalized = value.trim();
            Ok(!normalized.is_empty()
                && !normalized.eq_ignore_ascii_case("false")
                && normalized != "0")
        }

        fn visit_none<E>(self) -> Result<Self::Value, E> {
            Ok(false)
        }

        fn visit_unit<E>(self) -> Result<Self::Value, E> {
            Ok(false)
        }
    }

    deserializer.deserialize_any(HasLimitationVisitor)
}

fn parse_php_int_bool<E: de::Error>(value: u64) -> Result<bool, E> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        other => Err(E::custom(format!(
            "expected 0 or 1 for boolean, got {other}"
        ))),
    }
}

fn parse_php_i64_bool<E: de::Error>(value: i64) -> Result<bool, E> {
    u64::try_from(value)
        .map_err(|_| E::custom(format!("expected 0 or 1 for boolean, got {value}")))
        .and_then(parse_php_int_bool)
}

/// Deserializes an optional string field where `null`, `""`, or whitespace-only maps to `None`.
///
/// # Errors
///
/// Returns a deserialization error for unexpected JSON types.
pub fn optional_non_empty_string<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<String>::deserialize(deserializer)?;
    Ok(raw.and_then(|value| {
        let trimmed = value.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    }))
}

/// Deserializes an optional UUID field where `null` or `""` maps to `None`.
///
/// # Errors
///
/// Returns a deserialization error if a non-empty string is not a valid UUID.
pub fn optional_uuid<'de, D>(deserializer: D) -> Result<Option<Uuid>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<String>::deserialize(deserializer)?;
    match raw.as_deref().map(str::trim) {
        None | Some("") => Ok(None),
        Some(value) => Uuid::parse_str(value).map(Some).map_err(de::Error::custom),
    }
}

/// Deserializes an optional non-negative finite `f64` from a JSON number, numeric string, or
/// `null`. Negative, `NaN`, or infinite values are ignored and coerced to `None`.
///
/// # Errors
///
/// Returns a deserialization error for non-numeric strings or unexpected JSON types.
pub fn optional_non_negative_f64<'de, D>(deserializer: D) -> Result<Option<f64>, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum RawNumber {
        Float(f64),
        Text(String),
    }

    let Some(raw) = Option::<RawNumber>::deserialize(deserializer)? else {
        return Ok(None);
    };
    let value = match raw {
        RawNumber::Float(v) => v,
        RawNumber::Text(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return Ok(None);
            }
            trimmed.parse::<f64>().map_err(de::Error::custom)?
        }
    };
    Ok((value.is_finite() && value >= 0.0).then_some(value))
}

/// Deserializes an optional non-negative `u32` from a JSON integer or `null`.
///
/// Missing, `null`, negative, out-of-range, or unexpected JSON values deserialize to `None`
/// (logging unexpected non-null values at `debug`) so cloud limit responses never fail bootstrap.
///
/// # Errors
///
/// Returns a deserialization error only if the underlying JSON stream is malformed.
pub fn optional_non_negative_u32<'de, D>(deserializer: D) -> Result<Option<u32>, D::Error>
where
    D: Deserializer<'de>,
{
    let Some(raw) = Option::<serde_json::Value>::deserialize(deserializer)? else {
        return Ok(None);
    };
    match raw {
        serde_json::Value::Null => Ok(None),
        serde_json::Value::Number(num) => {
            let Some(val) = num.as_u64() else {
                tracing::debug!(raw = %num, "ignoring negative or non-integer u32 limit");
                return Ok(None);
            };
            match u32::try_from(val) {
                Ok(n) => Ok(Some(n)),
                Err(err) => {
                    tracing::debug!(raw = %num, error = %err, "ignoring out-of-range u32 limit");
                    Ok(None)
                }
            }
        }
        other => {
            tracing::debug!(raw = %other, "ignoring unexpected non-numeric u32 limit");
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde::Deserialize;
    use uuid::Uuid;

    use super::{
        empty_array_or_map, has_limitation, optional_empty_array_or_object,
        optional_non_empty_string, optional_non_negative_f64, optional_non_negative_u32,
        optional_uuid, php_bool,
    };

    #[derive(Debug, Deserialize)]
    struct MapBox {
        #[serde(default, deserialize_with = "empty_array_or_map")]
        items: BTreeMap<String, u32>,
    }

    #[derive(Debug, Deserialize)]
    struct BoolBox {
        #[serde(default, deserialize_with = "php_bool")]
        manual: bool,
    }

    #[derive(Debug, Deserialize)]
    struct LimitBox {
        #[serde(default, deserialize_with = "has_limitation")]
        has_limitation: bool,
    }

    #[derive(Debug, Deserialize)]
    struct OptUuidBox {
        #[serde(default, deserialize_with = "optional_uuid")]
        root_id: Option<Uuid>,
    }

    #[test]
    fn empty_array_coerces_to_empty_map_and_non_empty_fails() {
        let empty: Result<MapBox, _> = serde_json::from_str(r#"{"items": []}"#);
        assert!(empty.is_ok_and(|b| b.items.is_empty()));

        let null_val: Result<MapBox, _> = serde_json::from_str(r#"{"items": null}"#);
        assert!(null_val.is_ok_and(|b| b.items.is_empty()));

        let obj: Result<MapBox, _> = serde_json::from_str(r#"{"items": {"a": 1}}"#);
        assert!(obj.is_ok_and(|b| b.items.get("a") == Some(&1)));

        let non_empty_arr: Result<MapBox, _> = serde_json::from_str(r#"{"items": [1]}"#);
        assert!(non_empty_arr.is_err());
    }

    #[test]
    fn php_bool_accepts_zero_one_and_bool() {
        assert!(serde_json::from_str::<BoolBox>(r#"{"manual": 1}"#).is_ok_and(|b| b.manual));
        assert!(serde_json::from_str::<BoolBox>(r#"{"manual": 0}"#).is_ok_and(|b| !b.manual));
        assert!(serde_json::from_str::<BoolBox>(r#"{"manual": true}"#).is_ok_and(|b| b.manual));
        assert!(serde_json::from_str::<BoolBox>(r#"{"manual": null}"#).is_ok_and(|b| !b.manual));
        assert!(serde_json::from_str::<BoolBox>(r#"{"manual": 2}"#).is_err());
    }

    #[test]
    fn has_limitation_handles_bool_and_timestamp_strings() {
        assert!(
            serde_json::from_str::<LimitBox>(r#"{"has_limitation": true}"#)
                .is_ok_and(|b| b.has_limitation)
        );
        assert!(
            serde_json::from_str::<LimitBox>(r#"{"has_limitation": "2026-01-01"}"#)
                .is_ok_and(|b| b.has_limitation)
        );
        assert!(
            serde_json::from_str::<LimitBox>(r#"{"has_limitation": "false"}"#)
                .is_ok_and(|b| !b.has_limitation)
        );
        assert!(
            serde_json::from_str::<LimitBox>(r#"{"has_limitation": "0"}"#)
                .is_ok_and(|b| !b.has_limitation)
        );
        assert!(
            serde_json::from_str::<LimitBox>(r#"{"has_limitation": ""}"#)
                .is_ok_and(|b| !b.has_limitation)
        );
        assert!(
            serde_json::from_str::<LimitBox>(r#"{"has_limitation": 1}"#)
                .is_ok_and(|b| b.has_limitation)
        );
        assert!(
            serde_json::from_str::<LimitBox>(r#"{"has_limitation": 0}"#)
                .is_ok_and(|b| !b.has_limitation)
        );
        assert!(serde_json::from_str::<LimitBox>(r#"{"has_limitation": 2}"#).is_err());
    }

    #[derive(Debug, Deserialize)]
    struct OptStrBox {
        #[serde(default, deserialize_with = "optional_non_empty_string")]
        cursor: Option<String>,
    }

    #[test]
    fn optional_non_empty_string_coerces_blank_and_null_to_none() {
        for (raw, expected) in [
            (r#"{"cursor": null}"#, None),
            (r#"{"cursor": ""}"#, None),
            (r#"{"cursor": "   "}"#, None),
            (r"{}", None),
            (r#"{"cursor": " file-2 "}"#, Some("file-2")),
        ] {
            let parsed = serde_json::from_str::<OptStrBox>(raw)
                .ok()
                .and_then(|b| b.cursor);
            assert_eq!(parsed.as_deref(), expected, "raw={raw}");
        }
    }

    #[test]
    fn optional_uuid_handles_empty_string_and_valid_uuid() {
        assert!(
            serde_json::from_str::<OptUuidBox>(r#"{"root_id": ""}"#)
                .is_ok_and(|b| b.root_id.is_none())
        );
        assert!(
            serde_json::from_str::<OptUuidBox>(
                r#"{"root_id": "550e8400-e29b-41d4-a716-446655440000"}"#
            )
            .is_ok_and(|b| b.root_id.is_some())
        );
        assert!(serde_json::from_str::<OptUuidBox>(r#"{"root_id": "invalid"}"#).is_err());
    }

    #[derive(Debug, Deserialize)]
    struct FloatBox {
        #[serde(default, deserialize_with = "optional_non_negative_f64")]
        duration: Option<f64>,
    }

    #[derive(Debug, Deserialize, PartialEq, Eq)]
    struct InnerObj {
        value: String,
    }

    #[derive(Debug, Deserialize)]
    struct OptObjBox {
        #[serde(default, deserialize_with = "optional_empty_array_or_object")]
        inner: Option<InnerObj>,
    }

    #[test]
    fn optional_non_negative_f64_handles_numbers_strings_null_and_negatives() {
        for (raw, expected) in [
            (r#"{"duration": 42}"#, Some(42.0)),
            (r#"{"duration": 12.5}"#, Some(12.5)),
            (r#"{"duration": " 9.25 "}"#, Some(9.25)),
            (r#"{"duration": ""}"#, None),
            (r#"{"duration": null}"#, None),
            (r#"{"duration": -5}"#, None),
            (r#"{"duration": -0.5}"#, None),
            (r#"{"duration": "NaN"}"#, None),
            (r#"{"duration": "inf"}"#, None),
        ] {
            let parsed = serde_json::from_str::<FloatBox>(raw)
                .ok()
                .and_then(|b| b.duration);
            assert_eq!(parsed, expected, "raw={raw}");
        }
        assert!(serde_json::from_str::<FloatBox>(r#"{"duration": "abc"}"#).is_err());
    }

    #[test]
    fn optional_empty_array_or_object_handles_null_empty_array_object_and_rejects_non_empty() {
        assert_eq!(
            serde_json::from_str::<OptObjBox>(r#"{"inner": null}"#)
                .ok()
                .and_then(|b| b.inner),
            None
        );
        assert_eq!(
            serde_json::from_str::<OptObjBox>(r#"{"inner": []}"#)
                .ok()
                .and_then(|b| b.inner),
            None
        );
        assert_eq!(
            serde_json::from_str::<OptObjBox>(r#"{"inner": {"value": "ok"}}"#)
                .ok()
                .and_then(|b| b.inner),
            Some(InnerObj {
                value: "ok".to_owned(),
            })
        );
        assert!(serde_json::from_str::<OptObjBox>(r#"{"inner": [1]}"#).is_err());
    }

    #[derive(Debug, Deserialize)]
    struct U32Box {
        #[serde(default, deserialize_with = "optional_non_negative_u32")]
        limit: Option<u32>,
    }

    #[test]
    fn optional_non_negative_u32_handles_integers_null_negative_and_invalid() {
        for (raw, expected) in [
            (r#"{"limit": 1}"#, Some(1)),
            (r#"{"limit": 0}"#, Some(0)),
            (r#"{"limit": 42}"#, Some(42)),
            (r#"{"limit": -1}"#, None),
            (r#"{"limit": null}"#, None),
            (r"{}", None),
            (r#"{"limit": 1.5}"#, None),
            (r#"{"limit": "1"}"#, None),
        ] {
            let parsed = serde_json::from_str::<U32Box>(raw)
                .ok()
                .and_then(|b| b.limit);
            assert_eq!(parsed, expected, "raw={raw}");
        }
    }
}
