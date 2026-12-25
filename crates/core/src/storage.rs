use crate::Text;
use std::{
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Revision {
    size: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
}

impl Revision {
    pub(crate) fn from_metadata(meta: fs::Metadata) -> Self {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Self {
            size: meta.len(),
            modified: meta.modified().ok(),
            #[cfg(unix)]
            identity: (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec()),
        }
    }

    pub fn read(path: &Path) -> io::Result<Option<Self>> {
        match fs::metadata(path) {
            Ok(meta) => Ok(Some(Self::from_metadata(meta))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
}

pub enum SaveOutcome {
    Saved(Revision),
    Changed(Option<Revision>),
}

fn target(path: &Path) -> io::Result<PathBuf> {
    let mut path = path.to_path_buf();
    for _ in 0..40 {
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_symlink() => {
                let link = fs::read_link(&path)?;
                path = path.with_file_name(link);
            }
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(path),
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("too many symbolic links"))
}

/// Write beside the target, then replace it. A failed write leaves the target intact.
pub fn write_atomic(
    path: &Path,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<()> {
    replace(path, write, || Ok(true)).map(|_| ())
}

pub fn save_text(path: &Path, text: &Text, expected: Option<Revision>) -> io::Result<SaveOutcome> {
    let mut actual = Revision::read(path)?;
    if actual != expected {
        return Ok(SaveOutcome::Changed(actual));
    }
    let file = replace(
        path,
        |file| {
            let mut writer = BufWriter::new(file);
            text.write_to(&mut writer)?;
            writer.flush()
        },
        || {
            actual = Revision::read(path)?;
            Ok(actual == expected)
        },
    )?;
    match file {
        Some(file) => Ok(SaveOutcome::Saved(Revision::from_metadata(
            file.metadata()?,
        ))),
        None => Ok(SaveOutcome::Changed(actual)),
    }
}

fn replace(
    path: &Path,
    write: impl FnOnce(&mut File) -> io::Result<()>,
    unchanged: impl FnOnce() -> io::Result<bool>,
) -> io::Result<Option<File>> {
    let path = target(path)?;
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let permissions = match fs::metadata(&path) {
        Ok(meta) if meta.is_file() => {
            if meta.permissions().readonly() {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "file is read-only",
                ));
            }
            // Check write access to the file before we replace its directory entry.
            File::options().write(true).open(&path)?;
            Some(meta.permissions())
        }
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "target is not a regular file",
            ));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            fs::create_dir_all(dir)?;
            None
        }
        Err(e) => return Err(e),
    };
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    write(temp.as_file_mut())?;
    if let Some(permissions) = permissions {
        temp.as_file().set_permissions(permissions)?;
    }
    temp.as_file().sync_all()?;
    if !unchanged()? {
        return Ok(None);
    }
    let file = temp.persist(&path).map_err(|e| e.error)?;
    #[cfg(unix)]
    let _ = File::open(dir).and_then(|dir| dir.sync_all());
    Ok(Some(file))
}
