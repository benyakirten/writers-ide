use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

use git2::{Config, FileMode, Index, IndexEntry, ObjectType, Oid, Repository, Signature};

use super::{oid_text, TrialResult, INDEX_DIRTY, INDEX_LIMIT};

pub(super) struct Embedded {
    scratch: PathBuf,
}

impl Embedded {
    pub(super) fn open(scratch: &Path) -> TrialResult<Self> {
        let backend = Self {
            scratch: scratch.to_path_buf(),
        };
        backend.repository()?;
        Ok(backend)
    }

    fn repository(&self) -> TrialResult<Repository> {
        let repo = Repository::open_bare(&self.scratch)?;
        // Opening bare reads only the scratch repository's format. Keep subsequent operations
        // from loading system or user config when they first access the object database.
        repo.set_config(&Config::new()?)?;
        Ok(repo)
    }

    pub(super) fn read(&self, id: &str, kind: &str, limit: usize) -> TrialResult<Vec<u8>> {
        let id = parse_id(id)?;
        let expected_kind = match kind {
            "blob" => ObjectType::Blob,
            "tree" => ObjectType::Tree,
            "commit" => ObjectType::Commit,
            _ => return Err("Unexpected Git object type.".into()),
        };
        // The caller can replace a scratch loose file when checking a publication collision.
        // Use a fresh object cache so the check reads that file, not the previously written object.
        let repo = self.repository()?;
        let odb = repo.odb()?;
        let (size, actual_kind) = odb.read_header(id)?;
        if size > limit || actual_kind != expected_kind {
            return Err("Git object has an unexpected type or exceeds its size limit.".into());
        }
        let object = odb.read(id)?;
        if object.len() != size || object.kind() != expected_kind {
            return Err("Unexpected Git object length or type.".into());
        }
        let body = object.data();
        let actual_id = Oid::hash_object(expected_kind, body)?;
        if actual_id != id {
            return Err("Loose Git object does not match its object ID.".into());
        }
        Ok(body.to_vec())
    }

    pub(super) fn write_blob(&self, bytes: &[u8]) -> TrialResult<String> {
        let repo = self.repository()?;
        let id = repo.blob(bytes)?;
        Ok(id.to_string())
    }

    pub(super) fn write_tree(&self, entries: [(&str, &str, bool); 2]) -> TrialResult<String> {
        if entries[0].0 == entries[1].0 {
            return Err("Duplicate Git tree entry.".into());
        }
        let repo = self.repository()?;
        let mut builder = repo.treebuilder(None)?;
        for (name, id, is_tree) in entries {
            let mode = if is_tree {
                FileMode::Tree
            } else {
                FileMode::Blob
            };
            builder.insert(name, parse_id(id)?, mode.into())?;
        }
        let id = builder.write()?;
        Ok(id.to_string())
    }

    pub(super) fn write_commit(&self, tree: &str, base: &str) -> TrialResult<String> {
        let repo = self.repository()?;
        let tree = repo.find_tree(parse_id(tree)?)?;
        let parent = repo.find_commit(parse_id(base)?)?;
        let signature = Signature::now("WIDE Snapshot Trial", "trial@example.invalid")?;
        let id = repo.commit(
            None,
            &signature,
            &signature,
            "Save trial snapshot\n",
            &tree,
            &[&parent],
        )?;
        Ok(id.to_string())
    }

    pub(super) fn replacement_index(
        &self,
        scratch: &Path,
        base_tree: &str,
        next_tree: &str,
        original: &[u8],
    ) -> TrialResult<Vec<u8>> {
        if original.len() > INDEX_LIMIT {
            return Err(INDEX_DIRTY.into());
        }
        let repo = self.repository()?;
        let private = tempfile::tempdir_in(scratch)?;
        if !matches_index(&repo, private.path(), base_tree, original)? {
            return Err(INDEX_DIRTY.into());
        }

        let next = repo.find_tree(parse_id(next_tree)?)?;
        let replacement_path = private.path().join("replacement");
        let mut replacement = Index::open(&replacement_path)?;
        replacement.read_tree(&next)?;
        replacement.write()?;
        read_index_bytes(&replacement_path)
    }

    pub(super) fn index_matches(
        &self,
        scratch: &Path,
        tree: &str,
        original: &[u8],
    ) -> TrialResult<bool> {
        if original.len() > INDEX_LIMIT {
            return Ok(false);
        }
        let repo = self.repository()?;
        let private = tempfile::tempdir_in(scratch)?;
        matches_index(&repo, private.path(), tree, original)
    }
}

fn matches_index(
    repo: &Repository,
    private: &Path,
    tree: &str,
    original: &[u8],
) -> TrialResult<bool> {
    let expected_path = private.join("expected");
    let base = repo.find_tree(parse_id(tree)?)?;
    let mut expected = Index::open(&expected_path)?;
    expected.read_tree(&base)?;
    expected.write()?;
    let canonical = read_index_bytes(&expected_path)?;
    if !has_plain_index_layout(original, &canonical, &expected) {
        return Ok(false);
    }

    let original_path = private.join("original");
    fs::write(&original_path, original)?;
    let Ok(actual) = Index::open(&original_path) else {
        return Ok(false);
    };
    if actual.len() != expected.len() || actual.has_conflicts() {
        return Ok(false);
    }
    Ok(actual.iter().zip(expected.iter()).all(same_entry))
}

fn parse_id(id: &str) -> TrialResult<Oid> {
    let full_id = oid_text(id.as_bytes())?;
    Ok(Oid::from_str(full_id)?)
}

fn read_index_bytes(path: &Path) -> TrialResult<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(INDEX_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > INDEX_LIMIT {
        return Err("The private Git index exceeds its size limit.".into());
    }
    Ok(bytes)
}

fn same_entry((actual, expected): (IndexEntry, IndexEntry)) -> bool {
    actual.path == expected.path
        && actual.id == expected.id
        && actual.mode == expected.mode
        && actual.flags == expected.flags
        && actual.flags_extended == 0
}

fn has_plain_index_layout(original: &[u8], canonical: &[u8], expected: &Index) -> bool {
    // git2 does not expose resolve-undo or arbitrary extensions. Before opening the copy,
    // require plain, padded v2/v3 entries and allow only libgit2's matching TREE cache (or no
    // extension). This also keeps untrusted entry counts and extension payloads out of its parser.
    const HEADER_LEN: usize = 12;
    const FLAGS_OFFSET: usize = 60;
    const PATH_OFFSET: usize = 62;
    const CHECKSUM_LEN: usize = 20;

    let Some(header) = original.get(..HEADER_LEN) else {
        return false;
    };
    if &header[..4] != b"DIRC"
        || !matches!(&header[4..8], [0, 0, 0, 2 | 3])
        || original[8..HEADER_LEN] != canonical[8..HEADER_LEN]
    {
        return false;
    }

    let mut offset = HEADER_LEN;
    for entry in expected.iter() {
        let entry_len = (PATH_OFFSET + entry.path.len() + 1).next_multiple_of(8);
        let fields = offset + FLAGS_OFFSET..offset + entry_len;
        if original.get(fields.clone()) != canonical.get(fields) {
            return false;
        }
        offset += entry_len;
    }

    let Some(extensions) = original
        .get(offset..)
        .and_then(|tail| tail.split_at_checked(tail.len().checked_sub(CHECKSUM_LEN)?))
        .map(|(extensions, _)| extensions)
    else {
        return false;
    };
    let cache = &canonical[offset..canonical.len() - CHECKSUM_LEN];
    extensions.is_empty() || extensions == cache
}
