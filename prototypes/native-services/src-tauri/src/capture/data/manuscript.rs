use super::{authored, Code};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

// A chapter-local sequence makes regeneration independent of read order and Git IDs.
struct Prose(u32);

impl Prose {
    fn pick(&mut self, words: &'static [&'static str]) -> &'static str {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        words[(self.0 >> 16) as usize % words.len()]
    }

    fn passage(&mut self) -> String {
        let name = self.pick(&[
            "Ada", "Rowan", "Nell", "Isabel", "Sam", "Tobias", "Lin", "Mira",
        ]);
        let time = self.pick(&["dawn", "noon", "midnight", "sunrise", "dusk", "daybreak"]);
        let color = self.pick(&["red", "silver", "amber", "green", "blue", "violet", "black"]);
        let object = self.pick(&[
            "lamp", "compass", "notebook", "key", "parcel", "violin", "kite",
        ]);
        let from = self.pick(&[
            "orchard", "mill", "pier", "station", "inn", "workshop", "library",
        ]);
        let to = self.pick(&[
            "harbor",
            "bridge",
            "tower",
            "farm",
            "observatory",
            "market",
            "river",
        ]);
        let place = self.pick(&[
            "lighthouse",
            "ferry",
            "barn",
            "chapel",
            "warehouse",
            "school",
        ]);
        let animal = self.pick(&["fox", "hound", "heron", "sparrow", "owl", "cat", "deer"]);
        let sky = self.pick(&["clouds", "mist", "smoke", "leaves", "seeds", "snow"]);
        let land = self.pick(&["valley", "sea", "fields", "rooftops", "lake", "hills"]);
        // Two sentences of 13 and 14 words. Vary the phrasing without changing the budget.
        let first = match self.pick(&["journey", "discovery"]) {
            "journey" => format!(
                "At {time}, {name} carried the {color} {object} from the {from} to the {to}."
            ),
            _ => format!(
                "Leaving the {from} at {time}, {name} found a {color} {object} near the {to}."
            ),
        };
        format!("{first} Behind the old {place}, a patient {animal} watched the {sky} drift across the {land}.")
    }
}

pub(in crate::plugin_native::capture) fn document(number: usize, title: &str) -> String {
    let mut prose = Prose(number as u32);
    let paragraph =
        |text: &str| json!({"type":"paragraph","content":[{"type":"text","text":text}]});
    let mut content = vec![paragraph(title)];
    for _ in 0..37 {
        let text = format!("{} {}", prose.passage(), prose.passage());
        content.push(paragraph(&text));
    }
    json!({"type":"doc","content":content}).to_string()
}

// Only chapter 42 changes. Keep one digest per distinct encoded body, not the prose.
pub(in crate::plugin_native::capture) struct Reference {
    seed: Vec<[u8; 32]>,
    edits: [[u8; 32]; 2],
    totals: [u64; 3],
}

fn chapter(number: usize, title: &str) -> Result<([u8; 32], u64), Code> {
    let source = document(number, title);
    let bytes = authored::body(source.as_bytes())?;
    let envelope: Value = serde_json::from_slice(&bytes).map_err(|_| Code::InvalidInput)?;
    let blocks = envelope["result"].as_array().ok_or(Code::InvalidInput)?;
    if blocks.len() != 38 {
        return Err(Code::InvalidInput);
    }
    let mut words = 0;
    for (index, block) in blocks.iter().enumerate() {
        let runs = block["runs"].as_array().ok_or(Code::InvalidInput)?;
        let [run] = runs.as_slice() else {
            return Err(Code::InvalidInput);
        };
        let text = run["text"].as_str().ok_or(Code::InvalidInput)?;
        let count = text.split_whitespace().count() as u64;
        if block["kind"] != "paragraph"
            || run["bold"] != false
            || run["italic"] != false
            || (index == 0 && text != title)
            || (index != 0 && count != 54)
        {
            return Err(Code::InvalidInput);
        }
        words += count;
    }
    Ok((Sha256::digest(bytes).into(), words))
}

impl Reference {
    pub(in crate::plugin_native::capture) fn new() -> Result<Self, Code> {
        let mut seed = Vec::with_capacity(100);
        let mut totals = [0; 3];
        for number in 1..=100 {
            let (digest, words) = chapter(number, &format!("Chapter {number}"))?;
            seed.push(digest);
            totals[0] += words;
            if number != 42 {
                totals[1] += words;
                totals[2] += words;
            }
        }
        let (first, first_words) = chapter(42, "Chapter 42 extra")?;
        let (second, second_words) = chapter(42, "Chapter 42 extra again")?;
        totals[1] += first_words;
        totals[2] += second_words;
        if totals != [200_000, 200_001, 200_002] {
            return Err(Code::InvalidInput);
        }
        Ok(Self {
            seed,
            edits: [first, second],
            totals,
        })
    }

    pub(in crate::plugin_native::capture) fn total(&self, version: usize) -> Option<u64> {
        self.totals.get(version).copied()
    }

    pub(in crate::plugin_native::capture) fn matches(
        &self,
        number: usize,
        version: usize,
        bytes: &[u8],
    ) -> bool {
        let expected = match (number, version) {
            (42, 1 | 2) => &self.edits[version - 1],
            (1..=100, 0..=2) => &self.seed[number - 1],
            _ => return false,
        };
        let digest: [u8; 32] = Sha256::digest(bytes).into();
        digest == *expected
    }
}
