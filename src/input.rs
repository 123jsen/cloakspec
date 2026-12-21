//! JSON objects represent keyed permissions and identities. A last-key-wins
//! decoder could silently erase a grant, even inside a nested client object.
use serde::de::{Deserialize, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};
use std::fmt;

pub fn parse(bytes: &[u8]) -> serde_json::Result<Value> {
    serde_json::from_slice::<Unique>(bytes).map(|u| u.0)
}

pub fn unique_value<'de, D: Deserializer<'de>>(d: D) -> Result<Value, D::Error> {
    Unique::deserialize(d).map(|u| u.0)
}
pub(crate) struct Unique(pub(crate) Value);
impl<'de> Deserialize<'de> for Unique {
    fn deserialize<D: Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        decoder.deserialize_any(Json).map(Unique)
    }
}

struct Json;
impl<'de> Visitor<'de> for Json {
    type Value = Value;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("JSON with unique keys")
    }
    fn visit_unit<E: Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_bool<E: Error>(self, v: bool) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_i64<E: Error>(self, v: i64) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_u64<E: Error>(self, v: u64) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_f64<E: Error>(self, v: f64) -> Result<Value, E> {
        // YAML also accepts infinities and NaN. Converting them to a JSON
        // Value directly silently substitutes null in a request or assertion.
        serde_json::Number::from_f64(v)
            .map(Value::Number)
            .ok_or_else(|| E::custom("non-finite JSON number"))
    }
    fn visit_str<E: Error>(self, v: &str) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Value, S::Error> {
        let mut items = Vec::new();
        while let Some(Unique(v)) = seq.next_element()? {
            items.push(v);
        }
        Ok(Value::Array(items))
    }
    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Value, M::Error> {
        let mut obj = Map::new();
        while let Some(name) = map.next_key::<String>()? {
            match obj.entry(name) {
                serde_json::map::Entry::Occupied(_) => {
                    return Err(M::Error::custom("duplicate JSON key"));
                }
                serde_json::map::Entry::Vacant(entry) => {
                    entry.insert(map.next_value::<Unique>()?.0);
                }
            }
        }
        Ok(Value::Object(obj))
    }
}

#[test]
fn unique_keys_are_checked_after_unescaping_and_at_every_depth() {
    for bytes in [
        r#"{"x":1,"x":2}"#,
        r#"[{"a":{"roles":[],"r\u006fles":["a"]}}]"#,
    ] {
        assert!(parse(bytes.as_bytes()).is_err());
    }
    let body = br#"{"x":[null,true,"text",-2,45,1.25,{"x":3},{"x":4}]}"#;
    assert_eq!(
        parse(body).unwrap(),
        serde_json::from_slice::<Value>(body).unwrap()
    );
}

/// The reader identifies the format. Only the caller knows how many inputs to suggest.
#[derive(Debug)]
pub enum WrongInput {
    ExpectedRealm,
    ExpectedFixture,
}

impl std::fmt::Display for WrongInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::ExpectedRealm => {
                "expected a named synthetic Keycloak import with realm and clients"
            }
            Self::ExpectedFixture => {
                "this looks like a Keycloak realm export. Expected a fixture keyed by case name"
            }
        })
    }
}

impl std::error::Error for WrongInput {}

pub fn input_hint(error: anyhow::Error, hint: &'static str) -> anyhow::Error {
    if error.is::<WrongInput>() {
        error.context(hint)
    } else {
        error
    }
}
