use serde::{Deserialize, Serialize};

use crate::project_session::CHAPTER_ID;

use super::{benchmark, message, store, BenchmarkSize, Body, LoadBenchmarkProfile, Seed, Store};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TransferSize {
    Small,
    Large,
}

impl TransferSize {
    fn profile(self) -> LoadBenchmarkProfile {
        match self {
            Self::Small => LoadBenchmarkProfile::Baseline,
            Self::Large => LoadBenchmarkProfile::Chapter,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferControl {
    small_bytes: usize,
    large_bytes: usize,
}

struct Sample {
    version: i64,
    text: String,
}

pub struct TransferBenchmark {
    small: Sample,
    large: Sample,
}

impl TransferBenchmark {
    pub fn prepare() -> Result<Self, String> {
        Ok(Self {
            small: prepare_sample(TransferSize::Small.profile())?,
            large: prepare_sample(TransferSize::Large.profile())?,
        })
    }

    fn sample(&self, size: TransferSize) -> &Sample {
        match size {
            TransferSize::Small => &self.small,
            TransferSize::Large => &self.large,
        }
    }

    pub fn control(&self) -> TransferControl {
        TransferControl {
            small_bytes: self.small.text.len(),
            large_bytes: self.large.text.len(),
        }
    }

    pub fn json(&self, size: TransferSize) -> Body {
        let sample = self.sample(size);
        Body {
            version: sample.version,
            text: sample.text.clone(),
            // This matches the body envelope, but there is no timed storage read.
            read_ms: 0.0,
        }
    }

    pub fn raw(&self, size: TransferSize) -> Vec<u8> {
        self.sample(size).text.as_bytes().to_vec()
    }

    pub fn verify_smoke(&self) -> Result<(), String> {
        for size in [TransferSize::Small, TransferSize::Large] {
            let sample = self.sample(size);
            if sample.version != benchmark::ACTIVE_CHAPTER_VERSION
                || !size
                    .profile()
                    .chapter_byte_range()
                    .contains(&sample.text.len())
                || !sample.text.contains(benchmark::CURRENT_ENDING)
                || sample.text.contains(store::OLDER_DRAFT)
                || !sample.text.contains("#research-1")
            {
                return Err(format!("unexpected cached Chapter Five sample: {size:?}"));
            }
        }
        Ok(())
    }
}

fn prepare_sample(profile: LoadBenchmarkProfile) -> Result<Sample, String> {
    let root = tempfile::Builder::new()
        .prefix("wide-incremental-transfer-")
        .tempdir()
        .map_err(message)?;
    drop(Store::seed(root.path(), Seed::Load(profile))?);
    let catalog = store::read_catalog(root.path(), None, profile.item_count())?;
    if catalog.point != BenchmarkSize::Points61.points() {
        return Err("unexpected active point for transfer benchmark".into());
    }
    let body = store::read_body(root.path(), catalog.point, CHAPTER_ID)?;
    root.close().map_err(message)?;
    Ok(Sample {
        version: body.version,
        text: body.text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::incremental_session::IncrementalFixture;
    use serde_json::{json, Value};

    #[test]
    fn transfer_size_accepts_only_named_samples() {
        for (name, size) in [
            ("small", TransferSize::Small),
            ("large", TransferSize::Large),
        ] {
            let parsed = serde_json::from_value::<TransferSize>(json!(name));
            assert_eq!(parsed.unwrap(), size);
        }
        for invalid in [
            json!(""),
            json!("Large"),
            json!("chapter"),
            json!("../small"),
            json!(1),
            Value::Null,
        ] {
            assert!(serde_json::from_value::<TransferSize>(invalid).is_err());
        }
    }

    #[test]
    fn transfer_responses_match_active_load_profiles_and_report_utf8_lengths() {
        let fixture = TransferBenchmark::prepare().unwrap();
        fixture.verify_smoke().unwrap();
        let control = fixture.control();
        assert!(control.small_bytes >= 8 * 1024 && control.small_bytes <= 13 * 1024);
        assert!(control.large_bytes >= 960 * 1024 && control.large_bytes <= 1088 * 1024);
        assert_eq!(
            serde_json::to_value(&control).unwrap(),
            json!({
                "smallBytes": control.small_bytes,
                "largeBytes": control.large_bytes,
            })
        );
        for (size, bytes) in [
            (TransferSize::Small, control.small_bytes),
            (TransferSize::Large, control.large_bytes),
        ] {
            let load = IncrementalFixture::start_load_benchmark(size.profile()).unwrap();
            let reader = load.reader().unwrap();
            let active = reader.catalog(None).unwrap();
            let expected = reader.body(active.point, CHAPTER_ID).unwrap();
            let json_body = serde_json::to_value(fixture.json(size)).unwrap();
            assert_eq!(
                json_body,
                json!({"version": expected.version, "text": expected.text, "readMs": 0.0})
            );
            let raw = fixture.raw(size);
            let text = json_body["text"].as_str().unwrap();
            assert_eq!(raw, text.as_bytes());
            assert_eq!(bytes, raw.len());
            assert!(!text.is_ascii());
        }
    }
}
