use super::Store;
use std::{
    ffi::OsString,
    fs::File,
    io::{self, Read, Write},
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const LIMIT: usize = 20;
const MAX_FILE_BYTES: u64 = 256 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History {
    pub enabled: bool,
    pub generation: u128,
    pub paths: Vec<PathBuf>,
}

impl Store {
    fn history_path(&self) -> PathBuf {
        self.0.with_file_name("recent-images")
    }

    pub fn history(&self) -> io::Result<History> {
        let _lock = self.lock()?;
        self.read_history(self.read()?.remember_recent_images)
    }

    /// Recheck a menu choice without waiting behind a pending privacy change.
    #[cfg(target_os = "macos")]
    pub fn try_history(&self) -> io::Result<History> {
        let lock = self.lock_file()?;
        lock.try_lock().map_err(io::Error::from)?;
        self.read_history(self.read()?.remember_recent_images)
    }

    pub fn clear_history(&self) -> io::Result<u128> {
        let _lock = self.lock()?;
        self.clear_history_locked()
    }

    pub(super) fn clear_history_locked(&self) -> io::Result<u128> {
        let observed = self.read_history(true).ok();
        // Recover even when this file was damaged or replaced. A time-based
        // generation cannot revert to the initial generation of an old window.
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        let generation = observed
            .and_then(|history| history.generation.checked_add(1))
            .map_or(now, |next| next.max(now));
        self.write_history(&History {
            generation,
            ..History::default()
        })?;
        Ok(generation)
    }

    /// Check eligibility and publish under the same lock as clear and disable.
    /// The callback must not re-enter a locking store method.
    pub fn with_recent_path<T>(
        &self,
        generation: u128,
        path: &Path,
        publish: impl FnOnce() -> T,
    ) -> io::Result<Option<T>> {
        let _lock = self.lock()?;
        if !self.read()?.remember_recent_images {
            return Ok(None);
        }
        let history = self.read_history(true)?;
        Ok(
            (history.generation == generation && history.paths.iter().any(|entry| entry == path))
                .then(publish),
        )
    }

    pub fn record_recent(&self, generation: u128, path: &Path) -> io::Result<()> {
        let _lock = self.lock()?;
        if !self.read()?.remember_recent_images {
            return Ok(());
        }
        let mut history = self.read_history(true)?;
        if history.generation != generation || !path.is_absolute() {
            return Ok(());
        }
        history.paths.retain(|entry| entry != path);
        history.paths.insert(0, path.to_owned());
        history.paths.truncate(LIMIT);
        self.write_history(&history)
    }

    pub(super) fn read_history(&self, enabled: bool) -> io::Result<History> {
        let file = match File::open(self.history_path()) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(History {
                    enabled,
                    ..History::default()
                });
            }
            Err(error) => return Err(error),
        };
        let mut text = String::new();
        file.take(MAX_FILE_BYTES + 1).read_to_string(&mut text)?;
        if text.len() as u64 > MAX_FILE_BYTES {
            return Err(io::Error::other("recent images file is too large"));
        }
        let mut lines = text.lines();
        let generation = lines
            .next()
            .and_then(|line| line.parse().ok())
            .ok_or_else(|| io::Error::other("invalid recent images file"))?;
        let paths = if enabled {
            lines.filter_map(decode_path).take(LIMIT).collect()
        } else {
            Vec::new()
        };
        Ok(History {
            enabled,
            generation,
            paths,
        })
    }

    fn write_history(&self, history: &History) -> io::Result<()> {
        let destination = self.history_path();
        let directory = destination.parent().expect("lock requires parent");
        let mut text = format!("{}\n", history.generation);
        for path in &history.paths {
            text.push_str(&encode_path(path));
            text.push('\n');
        }
        if text.len() as u64 > MAX_FILE_BYTES {
            return Err(io::Error::other("recent images file is too large"));
        }
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        file.write_all(text.as_bytes())?;
        file.persist(destination)?;
        Ok(())
    }
}

pub(super) fn decode_path(line: &str) -> Option<PathBuf> {
    if !line.len().is_multiple_of(2) || !line.is_ascii() {
        return None;
    }
    let bytes = (0..line.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&line[index..index + 2], 16).ok())
        .collect::<Option<Vec<_>>>()?;
    let path = PathBuf::from(OsString::from_vec(bytes));
    (path.is_absolute() && !path.as_os_str().as_bytes().contains(&0)).then_some(path)
}

pub(super) fn encode_path(path: &Path) -> String {
    use std::fmt::Write as _;
    let mut text = String::new();
    for byte in path.as_os_str().as_bytes() {
        write!(text, "{byte:02x}").expect("writing to a string cannot fail");
    }
    text
}
