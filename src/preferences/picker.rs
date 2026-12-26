use super::{
    Store,
    history::{decode_path, encode_path},
};
use std::{
    io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy)]
pub enum PickerKind {
    File,
    Folder,
}

impl PickerKind {
    fn revision_key(self) -> &'static str {
        match self {
            Self::File => "file_picker_revision",
            Self::Folder => "folder_picker_revision",
        }
    }

    fn revision(self, doc: &toml_edit::DocumentMut) -> i64 {
        doc.get(self.revision_key())
            .and_then(|v| v.as_integer())
            .unwrap_or_default()
    }

    fn key(self) -> &'static str {
        match self {
            Self::File => "file_picker_directory",
            Self::Folder => "folder_picker_directory",
        }
    }
}

impl Store {
    pub fn picker_location(&self, kind: PickerKind) -> io::Result<Option<(i64, Option<PathBuf>)>> {
        let doc = self.document()?;
        let prefs = Self::parse(&doc)?;
        Ok(prefs.remember_picker_locations.then(|| {
            let path = doc
                .get(kind.key())
                .and_then(|v| v.as_str())
                .and_then(decode_path);
            (prefs.picker_generation, path)
        }))
    }

    /// Capture the revision at confirmation, before waiting for a busy lock.
    /// Keep it for retries so a delayed write cannot replace a newer choice.
    pub fn record_picker_location(
        &self,
        kind: PickerKind,
        generation: i64,
        path: &Path,
        revision: &mut Option<i64>,
    ) -> io::Result<()> {
        if revision.is_none() {
            *revision = Some(kind.revision(&self.document()?));
        }
        let lock = self.lock_file()?;
        lock.try_lock().map_err(io::Error::from)?;
        let mut doc = self.document()?;
        let prefs = Self::parse(&doc)?;
        if prefs.remember_picker_locations
            && prefs.picker_generation == generation
            && *revision == Some(kind.revision(&doc))
            && path.is_absolute()
        {
            doc[kind.revision_key()] = toml_edit::value(fastrand::i64(..));
            doc[kind.key()] = toml_edit::value(encode_path(path));
            self.write_document(&doc)?;
        }
        Ok(())
    }
}
