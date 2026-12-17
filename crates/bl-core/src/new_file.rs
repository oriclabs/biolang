//! Writing a file that may already be there.

#[cfg(target_arch = "wasm32")]
pub use crate::disk::host::HostNewFile as NewFile;
#[cfg(not(target_arch = "wasm32"))]
pub use on_disk::NewFile;

#[cfg(not(target_arch = "wasm32"))]
mod on_disk {
    use std::fs::{self, File};
    use std::io::{self, Seek, Write};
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
            // Without room for the new text beside it, the old file is left alone:
            // written to in place, it would be lost when the writing fails.
            let (at, file) = beside(&old).map_err(|error| {
                io::Error::new(
                    error.kind(),
                    format!("there can be no new file beside it to write to first, so it was left as it was: {error}"),
                )
            })?;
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

        /// Puts the file under its name. Without this it is deleted.
        pub fn finish(mut self) -> io::Result<()> {
            if let Some(mut file) = self.file.take() {
                file.flush()?;
            }
            if let Some(old) = &self.replaces {
                // Where a file that another program has open cannot be replaced,
                // its text can.
                if fs::rename(&self.at, old).is_err() {
                    copy_over(&self.at, old)?;
                    let _ = fs::remove_file(&self.at);
                }
            }
            self.ours = false;
            Ok(())
        }
    }

    /// The regular file at `path`, through any links to it.
    fn old_file(path: &Path) -> Option<PathBuf> {
        // This program's own output, which may have been sent to a file.
        if ["/dev/stdout", "/dev/stderr", "/dev/fd", "/proc/self/fd"]
            .iter()
            .any(|own| path.starts_with(own))
        {
            return None;
        }
        // Some drives have files but cannot say where a path leads.
        let old = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        fs::metadata(&old).ok()?.is_file().then_some(old)
    }

    /// Puts the text of `new` in `old`. A copy of the old text is kept until
    /// that has worked, and put back when it has not.
    fn copy_over(new: &Path, old: &Path) -> io::Result<()> {
        let mut new = File::open(new)?;
        // Opened before anything is changed: a file that is locked stays as it is.
        let mut file = File::options().read(true).write(true).open(old)?;
        let (kept, mut copy) = beside(old)?;
        if let Err(error) = io::copy(&mut file, &mut copy) {
            drop(copy);
            let _ = fs::remove_file(&kept);
            return Err(error);
        }
        let mut put = |text: &mut File| {
            text.rewind()?;
            file.rewind()?;
            file.set_len(0)?;
            io::copy(text, &mut file).map(|_| ())
        };
        let done = put(&mut new);
        if let Err(error) = &done {
            if put(&mut File::open(&kept)?).is_err() {
                return Err(io::Error::other(format!(
                    "the writing stopped halfway ({error}); what was there before is in {}",
                    kept.display()
                )));
            }
        }
        drop(copy);
        let _ = fs::remove_file(&kept);
        done
    }

    /// A new file in the same folder, so that it can be renamed over `old`. Its
    /// name is short however long the old one is, as both have the same limit.
    fn beside(old: &Path) -> io::Result<(PathBuf, File)> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        loop {
            let n = COUNT.fetch_add(1, Ordering::Relaxed);
            let at = old.with_file_name(format!(".bl-{}-{n}.part", std::process::id()));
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

    /// Its name is as long as names may be, so one made longer is refused.
    #[test]
    fn a_long_name_is_no_reason_to_lose_a_file() {
        let folder = folder("long");
        let path = folder.join(format!("{}.fa", "n".repeat(247)));
        // Windows takes long paths only in this form.
        let path = fs::canonicalize(&folder)
            .unwrap()
            .join(path.file_name().unwrap());
        fs::write(&path, "old").unwrap();
        NewFile::create(&path).unwrap().write_all(b"half").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "old");
        let mut writer = NewFile::create(&path).unwrap();
        writer.write_all(b"new").unwrap();
        writer.finish().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "new");
        assert_eq!(files(&folder), 1);
    }

    /// The file may be written to, but its folder takes no new files.
    #[cfg(unix)]
    #[test]
    fn a_locked_folder_keeps_the_old_file() {
        use std::os::unix::fs::PermissionsExt;
        let folder = folder("locked");
        let path = folder.join("a.txt");
        fs::write(&path, "old").unwrap();
        let lock = |mode| fs::set_permissions(&folder, fs::Permissions::from_mode(mode)).unwrap();
        lock(0o555);
        // Root may add files all the same.
        if File::create(folder.join("b")).is_err() {
            let error = NewFile::create(&path).err().unwrap().to_string();
            assert!(error.contains("left as it was"), "{error}");
            assert_eq!(fs::read_to_string(&path).unwrap(), "old");
            // Locked while the new text is being written.
            lock(0o755);
            let mut writer = NewFile::create(&path).unwrap();
            writer.write_all(b"new").unwrap();
            lock(0o555);
            assert!(writer.finish().is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), "old");
        }
        lock(0o755);
    }

    /// Windows does not replace a file that another program has open, unless
    /// that program allows it.
    #[cfg(windows)]
    #[test]
    fn a_file_another_program_has_open() {
        use std::os::windows::fs::OpenOptionsExt;
        const READ: u32 = 1;
        const WRITE: u32 = 2;
        let folder = folder("open");
        let path = folder.join("a.txt");
        for (share, after) in [(READ | WRITE, "new"), (READ, "old old")] {
            fs::write(&path, "old old").unwrap();
            let mut writer = NewFile::create(&path).unwrap();
            writer.write_all(b"new").unwrap();
            let other = File::options()
                .read(true)
                .share_mode(share)
                .open(&path)
                .unwrap();
            assert_eq!(writer.finish().is_ok(), after == "new");
            drop(other);
            assert_eq!(fs::read_to_string(&path).unwrap(), after);
            assert_eq!(files(&folder), 1);
        }
    }
}
