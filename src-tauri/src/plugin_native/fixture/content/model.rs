use super::{Change, Code, Mode, MIB};
use serde::Serialize;
use std::{
    collections::{HashMap, VecDeque},
    io,
    rc::Rc,
};

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(super) struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(super) enum Block {
    Paragraph { runs: Vec<Run> },
    Heading { level: u8, runs: Vec<Run> },
    PageBreak,
}

pub(super) fn paragraph(text: String) -> Block {
    Block::Paragraph {
        runs: vec![Run {
            text,
            bold: false,
            italic: false,
        }],
    }
}

// Count escaped JSON bytes without allocating a second copy of a large body.
#[derive(Default)]
struct Size(usize);
impl io::Write for Size {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 += bytes.len();
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(super) fn encoded(value: &impl Serialize) -> usize {
    let mut size = Size::default();
    serde_json::to_writer(&mut size, value).unwrap();
    size.0
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Summary {
    pub id: String,
    pub title: String,
    pub content_version: String,
}

#[derive(Clone)]
enum Source {
    Generated(usize),
    Authored(Rc<Vec<Block>>, usize),
}

#[derive(Clone)]
pub(super) struct Chapter {
    pub summary: Summary,
    source: Source,
}

impl Chapter {
    pub fn generated(number: usize) -> Self {
        Self {
            summary: Summary {
                id: number.to_string(),
                title: format!("Chapter {number}"),
                content_version: format!("seed-{number}"),
            },
            source: Source::Generated(number),
        }
    }

    pub fn load(&self) -> Result<Vec<Block>, Code> {
        match &self.source {
            Source::Generated(number) => Ok(vec![paragraph(format!("Chapter {number}"))]),
            Source::Authored(_, bytes) if *bytes > 8 * MIB => Err(Code::LimitExceeded),
            Source::Authored(blocks, _) => Ok(blocks.as_ref().clone()),
        }
    }
}

#[derive(Clone)]
pub(super) struct Revision {
    pub title: String,
    pub chapters: Vec<Chapter>,
}

impl Revision {
    fn versions(&self) -> HashMap<&str, &str> {
        self.chapters
            .iter()
            .map(|c| (c.summary.id.as_str(), c.summary.content_version.as_str()))
            .collect()
    }

    pub fn charge(&self, mode: Mode, recorded: &Self, version: &str) -> Result<usize, Code> {
        if self.chapters.len() > 10_000 {
            return Err(Code::LimitExceeded);
        }
        #[derive(Serialize)]
        struct Outline<'a> {
            freshness: Mode,
            version: &'a str,
            title: &'a str,
            chapters: Vec<&'a Summary>,
        }
        let outline = Outline {
            freshness: mode,
            version,
            title: &self.title,
            chapters: self.chapters.iter().map(|c| &c.summary).collect(),
        };
        let mut bytes = encoded(&outline);
        if bytes > 2 * MIB {
            return Err(Code::LimitExceeded);
        }
        if mode == Mode::Live {
            let baseline = recorded.versions();
            for chapter in &self.chapters {
                let summary = &chapter.summary;
                if baseline.get(summary.id.as_str()).copied()
                    != Some(summary.content_version.as_str())
                {
                    if let Source::Authored(_, size) = chapter.source {
                        bytes += size;
                    }
                }
            }
        }
        Ok(bytes)
    }
}

// Only accepted edits enter live. A queued recording pins its own immutable state,
// independently of both the current live state and the active history position.
pub(super) struct History {
    pub live: Rc<Revision>,
    recorded: Vec<Rc<Revision>>,
    active: usize,
    queue: VecDeque<Rc<Revision>>,
    pub uncertain: bool,
    next_body: usize,
}

impl History {
    pub fn new(count: usize) -> Self {
        let live = Rc::new(Revision {
            title: "Manuscript".into(),
            chapters: (1..=count).map(Chapter::generated).collect(),
        });
        Self {
            recorded: vec![live.clone()],
            live,
            active: 0,
            queue: VecDeque::new(),
            uncertain: false,
            next_body: 0,
        }
    }

    pub fn current(&self, mode: Mode) -> &Rc<Revision> {
        match mode {
            Mode::Live => &self.live,
            Mode::Recorded => &self.recorded[self.active],
        }
    }

    pub fn edit(&mut self, id: &str, body: Vec<Block>) -> Result<Change, Code> {
        if body
            .iter()
            .any(|b| matches!(b, Block::Heading{level,..} if !(1..=6).contains(level)))
        {
            return Err(Code::UnsupportedEntry);
        }
        let chapter = Rc::make_mut(&mut self.live)
            .chapters
            .iter_mut()
            .find(|c| c.summary.id == id)
            .ok_or(Code::NotFound)?;
        let bytes = encoded(&body);
        self.next_body += 1;
        chapter.source = Source::Authored(Rc::new(body), bytes);
        chapter.summary.content_version = format!("edit-{}", self.next_body);
        Ok(Change::body(id))
    }

    pub fn submit(&mut self) {
        self.queue.push_back(self.live.clone());
    }

    pub fn confirm(&mut self) -> Result<(), Code> {
        let revision = self.queue.pop_front().ok_or(Code::Unavailable)?;
        self.recorded.push(revision);
        self.active = self.recorded.len() - 1;
        self.uncertain = false;
        Ok(())
    }

    pub fn visit(&mut self, index: usize) -> Result<(), Code> {
        if self.uncertain
            || !self.queue.is_empty()
            || !Rc::ptr_eq(&self.live, self.current(Mode::Recorded))
        {
            return Err(Code::Unavailable);
        }
        self.live = self.recorded.get(index).ok_or(Code::NotFound)?.clone();
        self.active = index;
        Ok(())
    }
}
