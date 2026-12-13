//! Writing a file that may already be there.

#[cfg(target_arch = "wasm32")]
pub use crate::disk::host::HostNewFile as NewFile;
#[cfg(not(target_arch = "wasm32"))]
pub use on_disk::NewFile;

#[cfg(not(target_arch = "wasm32"))]
mod on_disk {
    use std::fs::{self, File};
    use std::io::{self, Write};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A file being written. While it is, what was under its name stays as it
    /// was: the new text goes to a file beside it, which takes its place in
    /// `finish`. So a stream can be written to the file it is read from, and a
    /// writer that fails leaves the old file, and not the half of a new one.
    pub struct NewFile {
        file: Option<File>,
        /// Where the text goes until it is finished.
        at: PathBuf,
        /// The file to replace, when `at` is not its name.
        replaces: Option<PathBuf>,
        /// Whether what is at `at` may be deleted when the writing fails.
        ours: bool,
    }

    impl NewFile {
        pub fn create(path: impl AsRef<Path>) -> io::Result<Self> {
            let path = path.as_ref();
            let Some(old) = old_file(path) else {
                // Nothing is there, or something that is not a file: a pipe, or a
                // device such as /dev/stdout.
                let ours = !path.exists();
                return Ok(Self {
                    file: Some(File::create(path)?),
                    at: path.to_path_buf(),
                    replaces: None,
                    ours,
                });
            };
            // A file that may not be written to may not be replaced either.
            File::options().write(true).open(&old)?;
            match beside(&old) {
                Ok((at, file)) => {
                    if let Ok(meta) = fs::metadata(&old) {
                        let _ = fs::set_permissions(&at, meta.permissions());
                    }
                    Ok(Self {
                        file: Some(file),
                        at,
                        replaces: Some(old),
                        ours: true,
                    })
                }
                // The folder takes no new files, but the file itself can be
                // written to.
                Err(_) => Ok(Self {
                    file: Some(File::create(&old)?),
                    at: old,
                    replaces: None,
                    ours: false,
                }),
            }
        }

        /// Puts the file under its name. Without this it is deleted.
        pub fn finish(mut self) -> io::Result<()> {
            if let Some(mut file) = self.file.take() {
                file.flush()?;
            }
            if let Some(old) = &self.replaces {
                // Where a file that is open for reading cannot be replaced, its
                // text can.
                if fs::rename(&self.at, old).is_err() {
                    fs::copy(&self.at, old)?;
                    let _ = fs::remove_file(&self.at);
                }
            }
            self.ours = false;
            Ok(())
        }
    }

    /// The regular file at `path`, through any links to it.
    fn old_file(path: &Path) -> Option<PathBuf> {
        let old = fs::canonicalize(path).ok()?;
        fs::metadata(&old).ok()?.is_file().then_some(old)
    }

    /// A new file in the same folder, so that it can be renamed over `old`.
    fn beside(old: &Path) -> io::Result<(PathBuf, File)> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let name = old.file_name().unwrap_or_default().to_string_lossy();
        loop {
            let n = COUNT.fetch_add(1, Ordering::Relaxed);
            let at = old.with_file_name(format!(".{name}.{}-{n}.part", std::process::id()));
            match File::options().write(true).create_new(true).open(&at) {
                Ok(file) => return Ok((at, file)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
    }

    impl Write for NewFile {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.file
                .as_mut()
                .expect("open until finished")
                .write(bytes)
        }

        fn flush(&mut self) -> io::Result<()> {
            self.file.as_mut().expect("open until finished").flush()
        }
    }

    impl Drop for NewFile {
        fn drop(&mut self) {
            // Closed first: Windows does not delete an open file.
            self.file.take();
            if self.ours {
                let _ = fs::remove_file(&self.at);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File};
    use std::io::{Read, Write};
    use std::path::{Path, PathBuf};

    fn folder(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("bl_new_file_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn files(folder: &Path) -> usize {
        fs::read_dir(folder).unwrap().count()
    }

    #[test]
    fn a_file_being_read_can_be_written() {
        let folder = folder("same");
        let path = folder.join("a.txt");
        fs::write(&path, "old text").unwrap();
        let mut reader = File::open(&path).unwrap();
        let mut writer = NewFile::create(&path).unwrap();
        let mut text = String::new();
        reader.read_to_string(&mut text).unwrap();
        writer.write_all(text.to_uppercase().as_bytes()).unwrap();
        writer.finish().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "OLD TEXT");
        assert_eq!(files(&folder), 1);
    }

    #[test]
    fn a_failed_write_leaves_what_was_there() {
        let folder = folder("failed");
        let (old, new) = (folder.join("old.txt"), folder.join("new.txt"));
        fs::write(&old, "old").unwrap();
        for path in [&old, &new] {
            NewFile::create(path).unwrap().write_all(b"half").unwrap();
        }
        assert_eq!(fs::read_to_string(&old).unwrap(), "old");
        assert_eq!(files(&folder), 1);
    }

    #[test]
    fn a_protected_file_stays() {
        let folder = folder("protected");
        let path = folder.join("a.txt");
        fs::write(&path, "old").unwrap();
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions.clone()).unwrap();
        // Root may write to it all the same.
        if File::options().write(true).open(&path).is_err() {
            assert!(NewFile::create(&path).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), "old");
        }
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        fs::set_permissions(&path, permissions).unwrap();
    }
}
