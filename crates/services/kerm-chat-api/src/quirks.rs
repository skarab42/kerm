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
    struct EmptyArrayOrObjectVisitor<T> {
        _marker: PhantomData<T>,
    }

    impl<'de, T> Visitor<'de> for EmptyArrayOrObjectVisitor<T>
    where
        T: Deserialize<'de> + Default,
    {
        type Value = T;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a JSON object, an empty array [], or null")
        }

        fn visit_none<E>(self) -> Result<Self::Value, E> {
            Ok(T::default())
        }

        fn visit_unit<E>(self) -> Result<Self::Value, E> {
            Ok(T::default())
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
            Ok(T::default())
        }

        fn visit_map<A>(self, map: A) -> Result<Self::Value, A::Error>
        where
            A: MapAccess<'de>,
        {
            T::deserialize(de::value::MapAccessDeserializer::new(map))
        }
    }

    deserializer.deserialize_any(EmptyArrayOrObjectVisitor {
        _marker: PhantomData,
    })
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
            match value {
                0 => Ok(Some(false)),
                1 => Ok(Some(true)),
                other => Err(E::custom(format!(
                    "expected 0 or 1 for boolean, got {other}"
                ))),
            }
        }

        fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            u64::try_from(value)
                .map_err(|_| E::custom(format!("expected 0 or 1 for boolean, got {value}")))
                .and_then(|v| self.visit_u64(v))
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

/// Deserializes kChat's `has_limitation` field, which may be a boolean, a PHP limitation
/// timestamp string, or `null`.
///
/// # Errors
///
/// Returns a deserialization error for unexpected JSON types.
pub fn has_limitation<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    struct HasLimitationVisitor;

    impl Visitor<'_> for HasLimitationVisitor {
        type Value = bool;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a boolean, string, or null")
        }

        fn visit_bool<E>(self, value: bool) -> Result<Self::Value, E> {
            Ok(value)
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde::Deserialize;
    use uuid::Uuid;

    use super::{empty_array_or_map, has_limitation, optional_uuid, php_bool};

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
}
