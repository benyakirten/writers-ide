//! Internal analysis reads. The opening, not a retained pin, owns object access.
use super::{format, Chapter, Dir, ObjectType, Oid, Project, Result, Scratch, DOCUMENT_LIMIT};
use std::{
    collections::BTreeMap,
    sync::{Arc, Weak},
};

#[derive(Clone)]
pub(in crate::local_project) struct Pin {
    objects: Weak<Dir>,
    pub(in crate::local_project) outline: Vec<Chapter>,
    pub(in crate::local_project) chapters: BTreeMap<String, Oid>,
}

impl Project {
    pub(in crate::local_project) fn analysis_objects(&self) -> Result<Arc<Dir>> {
        Ok(Arc::new(self.objects.try_clone()?))
    }

    pub(in crate::local_project) fn pin(&self, objects: &Arc<Dir>, expected: Oid) -> Result<Pin> {
        let active = self.current();
        if active.commit != expected
            || super::disk::dir_id(objects)? != super::disk::dir_id(&self.objects)?
        {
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
        let bytes = scratch.read(&objects, *oid, ObjectType::Blob, DOCUMENT_LIMIT)?;
        format::validate_document(&bytes)?;
        Ok(String::from_utf8(bytes)?)
    }
}

pub(in crate::local_project) fn pending_blob(document: &[u8]) -> Result<Oid> {
    let encoded = format::encode_document(document)?;
    Ok(Oid::hash_object(ObjectType::Blob, &encoded)?)
}
