use super::session;
use std::{fs::{self, File}, io::{self, BufReader, BufWriter, Read, Write}, path::{Path, PathBuf}};
use zein_core::{Buffer, Text, storage};

pub(super) struct Entry {
    pub snapshot: PathBuf,
    pub path: Option<PathBuf>,
}

pub(super) struct Store {
    base: Option<PathBuf>,
    run: Option<PathBuf>,
    leases: Vec<File>,
}

impl Store {
    pub(super) fn new(root: &Path) -> Self {
        let base = session::state_dir().map(|dir| dir.join("recovery").join(session::file_name(root)));
        Self { base, run: None, leases: vec![] }
    }

    pub(super) fn scan(&mut self) -> Vec<Entry> {
        let Some(base) = &self.base else { return vec![] };
        let mut entries = vec![];
        for dir in fs::read_dir(base).into_iter().flatten().flatten() {
            if !dir.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let Ok(lock) = File::options().read(true).write(true).open(dir.path().join("lock")) else { continue };
            if lock.try_lock().is_err() {
                continue;
            }
            let count = entries.len();
            for entry in fs::read_dir(dir.path()).into_iter().flatten().flatten() {
                if entry.file_name().to_str().and_then(|n| n.parse::<u64>().ok()).is_none()
                    || !entry.file_type().is_ok_and(|t| t.is_file()) {
                    continue;
                }
                let snapshot = entry.path();
                if let Ok((path, _)) = open(&snapshot) {
                    entries.push(Entry { snapshot, path });
                }
            }
            if entries.len() > count {
                self.leases.push(lock);
            }
        }
        entries.sort_by(|a, b| a.snapshot.cmp(&b.snapshot));
        entries
    }

    fn run(&mut self) -> io::Result<&Path> {
        if self.run.is_none() {
            let base = self.base.as_ref().ok_or_else(|| io::Error::other("no state folder"))?;
            fs::create_dir_all(base)?;
            let mut builder = tempfile::Builder::new();
            builder.prefix("run-");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                builder.permissions(fs::Permissions::from_mode(0o700));
            }
            let dir = builder.tempdir_in(base)?;
            let mut options = File::options();
            options.read(true).write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let lock = options.open(dir.path().join("lock"))?;
            lock.lock()?;
            self.leases.push(lock);
            self.run = Some(dir.keep());
        }
        Ok(self.run.as_deref().expect("recovery folder is open"))
    }

    pub(super) fn save(&mut self, id: u64, source: Option<&Path>, path: Option<&Path>, text: &Text) -> io::Result<()> {
        let snapshot = match source {
            Some(source) => source.to_path_buf(),
            None => self.run()?.join(id.to_string()),
        };
        let name = path.map_or(&[][..], |p| p.as_os_str().as_encoded_bytes());
        let len = u32::try_from(name.len()).map_err(io::Error::other)?;
        storage::write_atomic(&snapshot, |file| {
            let mut writer = BufWriter::new(file);
            writer.write_all(&len.to_le_bytes())?;
            writer.write_all(name)?;
            text.write_to(&mut writer)?;
            writer.flush()
        })
    }

    pub(super) fn remove(&self, id: u64, source: Option<PathBuf>) {
        if let Some(path) = source.or_else(|| self.run.as_ref().map(|dir| dir.join(id.to_string()))) {
            let _ = fs::remove_file(path);
        }
    }

    pub(super) fn finish(self, sources: Vec<PathBuf>) {
        for path in sources {
            let _ = fs::remove_file(path);
        }
        if let Some(run) = &self.run {
            let _ = fs::remove_dir_all(run);
        }
    }
}

pub(super) fn load(snapshot: &Path) -> io::Result<Buffer> {
    let (path, reader) = open(snapshot)?;
    Buffer::from_recovery(reader, path)
}

fn open(snapshot: &Path) -> io::Result<(Option<PathBuf>, BufReader<File>)> {
    let mut reader = BufReader::new(File::open(snapshot)?);
    let mut len = [0; 4];
    reader.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len) as usize;
    if len == 0 {
        return Ok((None, reader));
    }
    if len > 1024 * 1024 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid recovery path length"));
    }
    let mut name = vec![0; len];
    reader.read_exact(&mut name)?;
    #[cfg(unix)]
    let path = {
        use std::os::unix::ffi::OsStringExt;
        PathBuf::from(std::ffi::OsString::from_vec(name))
    };
    #[cfg(not(unix))]
    let path = PathBuf::from(String::from_utf8(name).map_err(io::Error::other)?);
    if !path.is_absolute() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid recovery path"));
    }
    Ok((Some(path), reader))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(dir: &Path) -> Store {
        Store { base: Some(dir.join("base")), run: None, leases: vec![] }
    }

    fn text() -> Text {
        Text::from_str("unsaved text")
    }

    #[test]
    fn remove_deletes_the_copy_of_a_saved_tab() {
        let tmp = tempfile::tempdir().unwrap();
        let mut store = store(tmp.path());
        store.save(7, None, None, &text()).unwrap();
        let snapshot = store.run.clone().unwrap().join("7");
        assert!(snapshot.exists());
        store.remove(7, None);
        assert!(!snapshot.exists());
    }

    #[test]
    fn remove_deletes_the_copy_found_after_a_crash() {
        let tmp = tempfile::tempdir().unwrap();
        let mut store = store(tmp.path());
        store.save(1, None, None, &text()).unwrap();
        let source = store.run.clone().unwrap().join("1");
        store.remove(9, Some(source.clone()));
        assert!(!source.exists());
    }

    #[test]
    fn finish_deletes_all_copies_and_the_run_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let mut store = store(tmp.path());
        store.save(1, None, None, &text()).unwrap();
        store.save(2, None, None, &text()).unwrap();
        let run = store.run.clone().unwrap();
        let old = tmp.path().join("old");
        fs::write(&old, "x").unwrap();
        store.finish(vec![old.clone()]);
        assert!(!run.exists());
        assert!(!old.exists());
    }

    #[cfg(unix)]
    #[test]
    fn only_the_owner_can_read_the_copies() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let mut store = store(tmp.path());
        store.save(1, None, None, &text()).unwrap();
        let run = store.run.clone().unwrap();
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&run), 0o700);
        assert_eq!(mode(&run.join("1")), 0o600);
        assert_eq!(mode(&run.join("lock")), 0o600);
    }
}
