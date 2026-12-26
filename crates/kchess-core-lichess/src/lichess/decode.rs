use serde::de::Error;
use serde::{Deserialize, Deserializer};

pub(crate) use kchess_core_base::decode::{Loose, Object, object, present, read};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Text<const MAX: usize>(pub String);

impl<'de, const MAX: usize> Deserialize<'de> for Text<MAX> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        if text.encode_utf16().count() > MAX {
            return Err(D::Error::custom(format!("longer than {MAX} characters")));
        }
        Ok(Text(text))
    }
}

impl<const MAX: usize> From<Text<MAX>> for String {
    fn from(text: Text<MAX>) -> String {
        text.0
    }
}

impl<const MAX: usize> std::ops::Deref for Text<MAX> {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Millis(pub i64);

impl<'de> Deserialize<'de> for Millis {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        f64::deserialize(deserializer).map(|ms| Millis(ms as i64))
    }
}

pub(crate) type List<T> = Loose<Vec<Loose<T>>>;

pub(crate) fn each<T>(list: &List<T>) -> impl Iterator<Item = &T> {
    list.0.iter().flatten().filter_map(|entry| entry.0.as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Debug, Deserialize, PartialEq)]
    struct Shape {
        name: Text<3>,
        #[serde(default, deserialize_with = "present")]
        strict: Option<u8>,
        #[serde(default)]
        loose: Option<u8>,
        #[serde(default)]
        any: Loose<u8>,
        at: Millis,
    }

    #[test]
    fn keys_read_by_their_rules() {
        let shape: Option<Shape> = read(&json!({ "name": "abc", "at": 1.9, "extra": true }));
        assert_eq!(
            shape,
            Some(Shape {
                name: Text("abc".into()),
                strict: None,
                loose: None,
                any: Loose(None),
                at: Millis(1),
            })
        );
        assert!(read::<Shape>(&json!({ "name": "abcd", "at": 0 })).is_none());
        assert!(read::<Shape>(&json!({ "name": "😀😀", "at": 0 })).is_none());
        assert!(read::<Shape>(&json!({ "name": "a", "at": 0, "strict": null })).is_none());
        assert!(read::<Shape>(&json!({ "name": "a", "at": 0, "loose": null })).is_some());
        assert!(read::<Shape>(&json!({ "name": "a" })).is_none());
        let any =
            |value| read::<Shape>(&json!({ "name": "a", "at": 0, "any": value })).map(|s| s.any);
        assert_eq!(any(json!(7)), Some(Loose(Some(7))));
        assert_eq!(any(json!("7")), Some(Loose(None)));
    }
}
