//! Private, version-one native fixture protocol. All counters are canonical strings.
use crate::wire::{self, Reply};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::Write;

pub(crate) const CONTROL_CAP: usize = 4096;
pub(crate) const OBSERVATION_CAP: usize = 1024 * 1024;
pub(crate) const TOTAL_CAP: usize = 32 * 1024 * 1024;
pub(crate) const CAPTURE_CAP: usize = 8 * 1024 * 1024;
pub(crate) const RESULT_CAP: usize = 256 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    pub version: u8,
    pub session: String,
    pub service: Option<String>,
    pub operation: Operation,
}
#[derive(Deserialize)]
#[serde(
    tag = "kind",
    deny_unknown_fields,
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum Operation {
    Attach,
    Synchronize {
        attachment: String,
    },
    Renew {
        attachment: String,
        challenge: String,
    },
    Observe {
        attachment: String,
        observation: Observation,
    },
    Review {
        request: Value,
    },
    Confirm {
        review: String,
        sequence: String,
        consent: bool,
    },
    Result {
        sequence: String,
    },
    Status,
    PrepareAck {
        attachment: String,
        action: String,
        sequence: String,
        generation: String,
        accepted: bool,
    },
    Applied {
        attachment: String,
        action: String,
        sequence: String,
        source: String,
        revision: String,
        report: ApplicationReport,
    },
    StatusAck {
        attachment: String,
        sequence: String,
    },
    RetireAck {
        attachment: String,
        challenge: String,
        highwater: String,
    },
    Release {
        attachment: String,
    },
    OpeningReserve {
        attachment: String,
        sequence: String,
        project: String,
    },
    OpeningUpdate {
        attachment: String,
        ticket: String,
        state: OpeningState,
        opening: Option<String>,
        reference_closed: bool,
        definitions_removed: bool,
    },
    ResourceSave {
        sequence: String,
        expected_revision: crate::plugin_registry::CommandResourceRevision,
        settings: crate::wire::Limits,
    },
    PolicyReview {
        policy: RetryPolicy,
    },
}
#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum OpeningState {
    Initializing,
    Live,
    Closing,
    CleanupFailed,
    Closed,
}
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum RetryPolicy {
    Automatic,
    Manual,
}
#[derive(Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Observation {
    pub generation: String,
    pub source: String,
    pub revision: String,
    pub catalog: String,
    pub planning_current: bool,
    pub recorder_healthy: bool,
    pub entered: bool,
    pub highwater: String,
    pub owned_action: Option<String>,
    #[serde(deserialize_with = "openings")]
    pub openings: Vec<OpeningObservation>,
    #[serde(deserialize_with = "instances")]
    pub instances: Vec<Value>,
}
#[derive(Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct OpeningObservation {
    pub ticket: String,
    pub opening: String,
    pub project: String,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ApplicationReport {
    #[serde(deserialize_with = "instances")]
    pub instances: Vec<Value>,
    pub complete: bool,
}

fn bounded_vec<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>, const N: usize>(
    decoder: D,
) -> Result<Vec<T>, D::Error> {
    struct Items<T, const N: usize>(std::marker::PhantomData<T>);
    impl<'de, T: Deserialize<'de>, const N: usize> serde::de::Visitor<'de> for Items<T, N> {
        type Value = Vec<T>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("bounded records")
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(
            self,
            mut sequence: A,
        ) -> Result<Vec<T>, A::Error> {
            let mut result = Vec::new();
            while result.len() < N {
                let Some(value) = sequence.next_element()? else {
                    return Ok(result);
                };
                result.push(value);
            }
            if sequence.next_element::<serde::de::IgnoredAny>()?.is_some() {
                return Err(serde::de::Error::custom("record limit"));
            }
            Ok(result)
        }
    }
    decoder.deserialize_seq(Items::<T, N>(std::marker::PhantomData))
}
fn instances<'de, D: serde::Deserializer<'de>>(decoder: D) -> Result<Vec<Value>, D::Error> {
    bounded_vec::<D, Value, 16>(decoder)
}
fn openings<'de, D: serde::Deserializer<'de>>(
    decoder: D,
) -> Result<Vec<OpeningObservation>, D::Error> {
    bounded_vec::<D, OpeningObservation, 2>(decoder)
}

pub(crate) fn fail(code: &str) -> Value {
    wire::error(code, code)
}
pub(crate) fn counter(value: &str) -> Reply<i64> {
    wire::decimal(value, false)
}
pub(crate) fn next(value: i64) -> Reply<i64> {
    value
        .checked_add(1)
        .ok_or_else(|| fail("counter-exhausted"))
}

pub(crate) fn encoded_len<T: Serialize>(value: &T, cap: usize) -> Reply<usize> {
    struct Counter {
        bytes: usize,
        cap: usize,
    }
    impl Write for Counter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if bytes.len() > self.cap.saturating_sub(self.bytes) {
                return Err(std::io::Error::other("encoded limit"));
            }
            self.bytes += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut counter = Counter { bytes: 0, cap };
    serde_json::to_writer(&mut counter, value).map_err(|_| fail("encoded-limit"))?;
    Ok(counter.bytes)
}

// A bounded writer stops serialization, rather than checking an unbounded allocation afterward.
pub(crate) fn encode<T: Serialize>(value: &T, cap: usize) -> Reply<String> {
    struct Output {
        bytes: Vec<u8>,
        cap: usize,
    }
    impl Write for Output {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if bytes.len() > self.cap.saturating_sub(self.bytes.len()) {
                return Err(std::io::Error::other("encoded limit"));
            }
            self.bytes.extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut output = Output {
        bytes: Vec::new(),
        cap,
    };
    serde_json::to_writer(&mut output, value).map_err(|_| fail("encoded-limit"))?;
    String::from_utf8(output.bytes).map_err(|_| fail("invalid-message"))
}

pub(crate) fn essential(raw: &str) -> Reply<bool> {
    if raw.len() > OBSERVATION_CAP || !raw.trim_start().starts_with('{') {
        return Err(fail("encoded-limit"));
    }
    if raw.len() > CONTROL_CAP {
        return Ok(false);
    }
    #[derive(Deserialize)]
    struct Class {
        operation: ClassOperation,
    }
    #[derive(Deserialize)]
    struct ClassOperation {
        kind: String,
    }
    // Only a control-sized header is inspected before reserving the DTO budget.
    // Large data messages do not run the graph preflight until after reservation.
    let class: Class = serde_json::from_str(raw).map_err(|_| fail("invalid-message"))?;
    Ok(matches!(
        class.operation.kind.as_str(),
        "renew" | "prepareAck" | "statusAck" | "retireAck" | "release" | "openingUpdate"
    ))
}

fn preflight(raw: &str) -> Reply<String> {
    if raw.len() > OBSERVATION_CAP || !raw.trim_start().starts_with('{') {
        return Err(fail("encoded-limit"));
    }
    // Check nesting and node/string budgets while streaming, before constructing a JSON graph.
    let mut decoder = serde_json::Deserializer::from_str(raw);
    bounded::Seed { depth: 0 }
        .deserialize(&mut decoder)
        .map_err(|_| fail("invalid-message"))?;
    decoder.end().map_err(|_| fail("invalid-message"))?;
    #[derive(Deserialize)]
    struct Class {
        operation: ClassOperation,
    }
    #[derive(Deserialize)]
    struct ClassOperation {
        kind: String,
    }
    // This pass ignores report bodies. Check the operation's raw encoded cap before DTO allocation.
    let class: Class = serde_json::from_str(raw).map_err(|_| fail("invalid-message"))?;
    let cap = match class.operation.kind.as_str() {
        "observe" => OBSERVATION_CAP,
        "applied" => RESULT_CAP + CONTROL_CAP,
        _ => CONTROL_CAP,
    };
    if raw.len() > cap {
        return Err(fail("encoded-limit"));
    }
    Ok(class.operation.kind)
}

pub(crate) fn parse(raw: &str) -> Reply<Request> {
    preflight(raw)?;
    let request: Request = serde_json::from_str(raw).map_err(|_| fail("invalid-message"))?;
    if request.version != 1 || request.session.len() > 256 {
        return Err(fail("invalid-message"));
    }
    Ok(request)
}
use serde::de::DeserializeSeed;
mod bounded {
    use serde::de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor};
    pub(super) struct Seed {
        pub depth: usize,
    }
    impl<'de> DeserializeSeed<'de> for Seed {
        type Value = ();
        fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
            if self.depth > 32 {
                return Err(de::Error::custom("depth"));
            }
            d.deserialize_any(self)
        }
    }
    impl<'de> Visitor<'de> for Seed {
        type Value = ();
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("bounded JSON")
        }
        fn visit_bool<E: de::Error>(self, _: bool) -> Result<(), E> {
            Ok(())
        }
        fn visit_i64<E: de::Error>(self, _: i64) -> Result<(), E> {
            Ok(())
        }
        fn visit_u64<E: de::Error>(self, _: u64) -> Result<(), E> {
            Ok(())
        }
        fn visit_f64<E: de::Error>(self, v: f64) -> Result<(), E> {
            if v.is_finite() {
                Ok(())
            } else {
                Err(E::custom("number"))
            }
        }
        fn visit_unit<E: de::Error>(self) -> Result<(), E> {
            Ok(())
        }
        fn visit_str<E: de::Error>(self, v: &str) -> Result<(), E> {
            if v.len() <= 65536 {
                Ok(())
            } else {
                Err(E::custom("string"))
            }
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<(), A::Error> {
            let mut count = 0;
            while a
                .next_element_seed(Seed {
                    depth: self.depth + 1,
                })?
                .is_some()
            {
                count += 1;
                if count > 64 {
                    return Err(de::Error::custom("collection"));
                }
            }
            Ok(())
        }
        fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<(), A::Error> {
            let mut keys = std::collections::BTreeSet::new();
            while let Some(key) = a.next_key::<String>()? {
                if key.len() > 256 || keys.len() >= 64 || !keys.insert(key) {
                    return Err(de::Error::custom("duplicate/collection"));
                }
                a.next_value_seed(Seed {
                    depth: self.depth + 1,
                })?;
            }
            Ok(())
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counting_serialization_matches_escaped_utf8_at_the_exact_cap() {
        for text in ["", "plain", "é\\\"\n\u{0000}", "\\\\\\\\"] {
            let value = serde_json::json!({"payload":text.repeat(100)});
            let encoded = encode(&value, CONTROL_CAP).unwrap();
            assert_eq!(encoded_len(&value, encoded.len()).unwrap(), encoded.len());
            assert!(encoded_len(&value, encoded.len() - 1).is_err());
        }
    }

    #[test]
    fn rejects_duplicates_unknown_roles_and_noncanonical_counters() {
        for raw in [
            r#"{"version":1,"session":"x","operation":{"kind":"status"},"role":"manager"}"#,
            r#"{"version":1,"version":1,"session":"x","operation":{"kind":"status"}}"#,
        ] {
            assert!(parse(raw).is_err());
        }
        for value in ["01", "-1", "+1", "9223372036854775808"] {
            assert!(counter(value).is_err());
        }
        assert!(encode(&"\\".repeat(100), 100).is_err());
    }
    #[test]
    fn encoded_depth_record_and_camelcase_boundaries() {
        let large=serde_json::json!({"version":1,"session":"s","service":"e","operation":{"kind":"review","request":{"padding":"x".repeat(CONTROL_CAP)}}}).to_string();
        assert_eq!(parse(&large).err().unwrap()["code"], "encoded-limit");
        let depth=format!("{{\"version\":1,\"session\":\"s\",\"operation\":{{\"kind\":\"review\",\"request\":{}{}}}}}","[".repeat(40),"]".repeat(40));
        assert!(parse(&depth).is_err());
        let observation=serde_json::json!({"version":1,"session":"s","operation":{"kind":"observe","attachment":"a","observation":{"generation":"1","source":"0","revision":"0","catalog":"c","planningCurrent":true,"recorderHealthy":true,"entered":false,"highwater":"0","ownedAction":null,"openings":[],"instances":vec![serde_json::json!({});17]}}}).to_string();
        assert!(parse(&observation).is_err());
        let opening = r#"{"version":1,"session":"s","service":"e","operation":{"kind":"openingUpdate","attachment":"a","ticket":"t","state":"cleanup-failed","opening":null,"referenceClosed":true,"definitionsRemoved":false}}"#;
        assert!(parse(opening).is_ok());
    }
}
