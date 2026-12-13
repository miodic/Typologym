use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::str::FromStr;

use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::InvalidValue;

pub const SLUG_MAX_CHARS: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Slug([u8; SLUG_MAX_CHARS]);

impl Slug {
    fn parse(s: &str, expected: &'static str) -> Result<Self, InvalidValue> {
        let bytes = s.as_bytes();
        let valid = !bytes.is_empty()
            && bytes.len() <= SLUG_MAX_CHARS
            && bytes
                .iter()
                .all(|&b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if !valid {
            return Err(InvalidValue::new(expected, s));
        }
        let mut slug = [0; SLUG_MAX_CHARS];
        for (dst, &src) in slug.iter_mut().zip(bytes) {
            *dst = src;
        }
        Ok(Self(slug))
    }

    fn as_str(&self) -> &str {
        let len = self
            .0
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(SLUG_MAX_CHARS);
        let bytes = self.0.get(..len).unwrap_or_default();
        core::str::from_utf8(bytes).expect("a slug holds only ASCII bytes")
    }
}

struct SlugVisitor(&'static str);

impl Visitor<'_> for SlugVisitor {
    type Value = Slug;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<Slug, E> {
        Slug::parse(v, self.0).map_err(E::custom)
    }
}

macro_rules! slug_id {
    ($name:ident, $expected:literal) => {
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(Slug);

        impl $name {
            #[must_use]
            pub fn as_str(&self) -> &str {
                self.0.as_str()
            }
        }

        impl TryFrom<&str> for $name {
            type Error = InvalidValue;

            fn try_from(s: &str) -> Result<Self, Self::Error> {
                Slug::parse(s, $expected).map(Self)
            }
        }

        impl FromStr for $name {
            type Err = InvalidValue;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                Self::try_from(s)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_tuple(stringify!($name))
                    .field(&self.as_str())
                    .finish()
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                deserializer
                    .deserialize_str(SlugVisitor($expected))
                    .map(Self)
            }
        }
    };
}

slug_id!(
    DomainId,
    "domain id of 1 to 32 lowercase ASCII letters, digits, and `-`"
);
slug_id!(
    TopicId,
    "topic id of 1 to 32 lowercase ASCII letters, digits, and `-`"
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalizedText {
    pub de: String,
    pub en: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TopicInfo {
    pub id: TopicId,
    pub name: LocalizedText,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Domain {
    pub id: DomainId,
    pub name: LocalizedText,
    pub description: LocalizedText,
    pub license: String,
    pub license_url: String,
    pub topics: Vec<TopicInfo>,
}

impl Domain {
    #[must_use]
    pub fn topic(&self, id: TopicId) -> Option<&TopicInfo> {
        self.topics.iter().find(|topic| topic.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    #[test]
    fn ids() {
        let longest = "abcdefghijabcdefghijabcdefghij12";
        for ok in ["wikipedia", "a", "earth-science", "x9", "-", longest] {
            assert_eq!(DomainId::try_from(ok).unwrap().as_str(), ok, "{ok}");
            assert_eq!(ok.parse::<TopicId>().unwrap().to_string(), ok, "{ok}");
        }
        let too_long = "abcdefghijabcdefghijabcdefghij123";
        for bad in [
            "",
            "Biology",
            "with_underscore",
            "ä",
            "a b",
            "a/b",
            too_long,
        ] {
            let error = DomainId::try_from(bad).unwrap_err();
            assert_eq!(error.found(), bad);
            assert!(error.to_string().contains(&alloc::format!("`{bad}`")));
            assert!(error.to_string().contains("domain id"), "{error}");
            let error = TopicId::try_from(bad).unwrap_err();
            assert!(error.to_string().contains("topic id"), "{error}");
        }
        assert!(DomainId::try_from("a").unwrap() < DomainId::try_from("a-").unwrap());
        assert!(DomainId::try_from("ab").unwrap() < DomainId::try_from("b").unwrap());
        let id: TopicId = serde_json::from_str(r#""earth-science""#).unwrap();
        assert_eq!(serde_json::to_string(&id).unwrap(), r#""earth-science""#);
        let error = serde_json::from_str::<TopicId>(r#""Earth""#).unwrap_err();
        assert!(error.to_string().contains("`Earth`"), "{error}");
        assert_eq!(alloc::format!("{id:?}"), r#"TopicId("earth-science")"#);
    }
}
