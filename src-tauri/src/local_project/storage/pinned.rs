//! Internal analysis reads. The opening, not a retained pin, owns object access.
use super::{format, Chapter, Dir, ObjectType, Oid, Project, Result, Scratch, DOCUMENT_LIMIT};
use std::{
    collections::BTreeMap,
    sync::{Arc, Weak},
};

pub(in crate::local_project) struct Objects {
    dir: Dir,
    layout: [super::Identity; 5],
}

#[derive(Clone)]
pub(in crate::local_project) struct Pin {
    objects: Weak<Objects>,
    pub(in crate::local_project) outline: Vec<Chapter>,
    pub(in crate::local_project) chapters: BTreeMap<String, Oid>,
}

impl Project {
    pub(in crate::local_project) fn analysis_objects(&self) -> Result<Arc<Objects>> {
        // Validate the retained handle on the opening worker. Pinning must not do I/O.
        let dir = self.objects.try_clone()?;
        if super::disk::dir_id(&dir)? != super::disk::dir_id(&self.objects)? {
            return Err("The project object directory changed.".into());
        }
        Ok(Arc::new(Objects {
            dir,
            layout: self.layout_ids,
        }))
    }

    pub(in crate::local_project) fn pin(
        &self,
        objects: &Arc<Objects>,
        expected: Oid,
    ) -> Result<Pin> {
        let active = self.current();
        if active.commit != expected || objects.layout != self.layout_ids {
            return Err("The project position changed.".into());
        }
        Ok(Pin {
            objects: Arc::downgrade(objects),
            outline: active.manifest.chapters.clone(),
            chapters: active.files.chapters.clone(),
        })
    }
}

impl Pin {
    pub(in crate::local_project) fn chapter(&self, id: &str) -> Result<String> {
        self.read_blob(id, |dir, oid| {
            Scratch::new()?.read(dir, oid, ObjectType::Blob, DOCUMENT_LIMIT)
        })
    }

    fn read_blob(
        &self,
        id: &str,
        read: impl FnOnce(&Dir, Oid) -> Result<Vec<u8>>,
    ) -> Result<String> {
        let oid = self.chapters.get(id).ok_or("Unknown chapter")?;
        let objects = self.objects.upgrade().ok_or("Closed opening")?;
        let bytes = read(&objects.dir, *oid)?;
        format::validate_document(&bytes)?;
        Ok(String::from_utf8(bytes)?)
    }
}

// The pass owns only disposable storage. Each read still needs a live opening.
#[derive(Default)]
pub(in crate::local_project) struct ReadPass(Option<Scratch>);

impl ReadPass {
    #[cfg(test)]
    pub(in crate::local_project) fn path(&self) -> Option<&std::path::Path> {
        self.0.as_ref().map(Scratch::test_path)
    }

    pub(in crate::local_project) fn chapter(&mut self, pin: &Pin, id: &str) -> Result<String> {
        self.chapter_observed(pin, id, |_| {})
    }

    pub(in crate::local_project) fn close(mut self) -> Option<std::io::Result<()>> {
        self.0.as_mut().map(Scratch::close)
    }

    pub(in crate::local_project) fn chapter_observed(
        &mut self,
        pin: &Pin,
        id: &str,
        copied: impl FnOnce(usize),
    ) -> Result<String> {
        pin.read_blob(id, |dir, oid| {
            if self.0.is_none() {
                self.0 = Some(Scratch::new()?);
            }
            let scratch = self.0.as_ref().unwrap();
            scratch.prior_snapshot_reader().read_observed(
                dir,
                oid,
                ObjectType::Blob,
                DOCUMENT_LIMIT,
                copied,
            )
        })
    }
}

pub(in crate::local_project) fn pending_blob(document: &[u8]) -> Result<Oid> {
    let encoded = format::encode_document(document)?;
    Ok(Oid::hash_object(ObjectType::Blob, &encoded)?)
}
