use serde::{de, Deserialize, Deserializer, Serialize};
use std::ops::Deref;

/// Unlike Option, this wrapper requires the field to be present during deserialization.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub(crate) struct Nullable<T>(pub(crate) Option<T>);
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Nullable<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        // deserialize_any (used by the untagged representation) rejects serde's
        // missing-field deserializer. deserialize_option would silently accept it.
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Present<T> {
            Value(T),
            Null(()),
        }
        match Present::<T>::deserialize(d)? {
            Present::Value(value) => Ok(Self(Some(value))),
            Present::Null(()) => Ok(Self(None)),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub(crate) struct Text<const N: usize>(String);
impl<const N: usize> Text<N> {
    pub(crate) fn new(value: &str) -> Result<Self, super::super::ProtocolError> {
        if value.len() > N || (N == 128 && value.is_empty()) {
            return Err(super::super::ProtocolError::InvalidInput);
        }
        Ok(Self(value.to_owned()))
    }
}
impl<const N: usize> Deref for Text<N> {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}
impl<'de, const N: usize> Deserialize<'de> for Text<N> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let value = String::deserialize(d)?;
        Self::new(&value).map_err(|_| de::Error::custom("bounded text"))
    }
}
pub(crate) type ActivationId = Text<128>;
pub(crate) type Diagnostic = Text<512>;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub(crate) struct List<T, const N: usize>(pub(crate) Vec<T>);
impl<'de, T: Deserialize<'de> + PartialEq, const N: usize> Deserialize<'de> for List<T, N> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Items<T, const N: usize>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de> + PartialEq, const N: usize> de::Visitor<'de> for Items<T, N> {
            type Value = List<T, N>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("bounded array")
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, mut a: A) -> Result<Self::Value, A::Error> {
                let mut values = Vec::new();
                loop {
                    if values.len() == N {
                        if a.next_element::<de::IgnoredAny>()?.is_some() {
                            return Err(de::Error::custom("array limit"));
                        }
                        break;
                    }
                    let next = a.next_element()?;
                    match next {
                        Some(value) => {
                            if values.contains(&value) {
                                return Err(de::Error::custom("duplicate array item"));
                            }
                            values.push(value);
                        }
                        None => break,
                    }
                }
                Ok(List(values))
            }
        }
        d.deserialize_seq(Items::<T, N>(std::marker::PhantomData))
    }
}

// The protocol version is a JSON integer, not a string.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ProtocolVersion;
impl Serialize for ProtocolVersion {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u8(1)
    }
}
impl<'de> Deserialize<'de> for ProtocolVersion {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        if u8::deserialize(d)? != 1 {
            return Err(de::Error::custom("unsupported version"));
        }
        Ok(Self)
    }
}
