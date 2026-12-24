//! Pieces the generated types are built from.

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

/// A JavaScript number, written as JavaScript writes it: `42` rather than `42.0`.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Default)]
pub struct Number(pub f64);

/// The largest whole number a JavaScript number holds exactly.
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

impl Serialize for Number {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self.0.fract() == 0.0 && self.0.abs() <= MAX_SAFE_INTEGER {
            serializer.serialize_i64(self.0 as i64)
        } else {
            serializer.serialize_f64(self.0)
        }
    }
}

impl<'de> Deserialize<'de> for Number {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        f64::deserialize(deserializer).map(Number)
    }
}

impl From<f64> for Number {
    fn from(value: f64) -> Self {
        Number(value)
    }
}

macro_rules! constant {
    ($name:ident, $value:literal) => {
        #[doc = concat!("A field that is always `", $value, "`.")]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
        pub struct $name;

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_bool($value)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                if bool::deserialize(deserializer)? == $value {
                    Ok($name)
                } else {
                    Err(de::Error::custom(concat!("expected ", $value)))
                }
            }
        }
    };
}
constant!(True, true);
constant!(False, false);

/// For a field that may be null but not missing. Without this, serde accepts both.
pub fn required<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer)
}

/// For a field where missing (`None`) and null (`Some(None)`) are different.
pub mod maybe_null {
    use super::*;

    pub fn serialize<S: Serializer, T: Serialize>(
        value: &T,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        value.serialize(serializer)
    }

    pub fn deserialize<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
    where
        D: Deserializer<'de>,
        T: Deserialize<'de>,
    {
        T::deserialize(deserializer).map(Some)
    }
}

/// An enum told apart by one field, which each variant's struct also holds.
macro_rules! tagged_union {
    (
        pub enum $name:ident by $tag:literal {
            $($variant:ident($type:ty) = $($value:literal)|+,)+
        }
    ) => {
        #[derive(Debug, Clone, PartialEq, Serialize)]
        #[serde(untagged)]
        pub enum $name {
            $($variant($type),)+
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                use serde::de::Error;
                let value = Value::deserialize(deserializer)?;
                let tag = value.get($tag).unwrap_or(&Value::Null);
                $(
                    if $(*tag == $value)||+ {
                        return serde_json::from_value(value).map($name::$variant).map_err(Error::custom);
                    }
                )+
                Err(Error::custom(format_args!("unknown {} {tag}", $tag)))
            }
        }
    };
}
pub(crate) use tagged_union;
