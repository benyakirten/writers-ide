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
        let oid = self.chapters.get(id).ok_or("Unknown chapter")?;
        let objects = self.objects.upgrade().ok_or("Closed opening")?;
        let scratch = Scratch::new()?;
        let bytes = scratch.read(&objects.dir, *oid, ObjectType::Blob, DOCUMENT_LIMIT)?;
        format::validate_document(&bytes)?;
        Ok(String::from_utf8(bytes)?)
    }
}

pub(in crate::local_project) fn pending_blob(document: &[u8]) -> Result<Oid> {
    let encoded = format::encode_document(document)?;
    Ok(Oid::hash_object(ObjectType::Blob, &encoded)?)
}
