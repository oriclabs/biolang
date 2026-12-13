//! Files, also in a build that has no file system.
//!
//! The readers and writers open files here. On a computer that is the
//! system's own `File`. WebAssembly has none, so there a `File` asks the
//! program around it, the `Host`, for the bytes: Node reads them from the
//! disk, and a web page from the files it was given.

use std::path::Path;

#[cfg(not(target_arch = "wasm32"))]
pub use std::fs::File;

#[cfg(target_arch = "wasm32")]
pub use host::HostFile as File;

/// Whether there is a file, or a folder where the system has them, at `path`.
pub fn exists(path: impl AsRef<Path>) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    return path.as_ref().exists();
    #[cfg(target_arch = "wasm32")]
    File::open(path).is_ok()
}

/// Whether there is a file, and not a folder, at `path`.
pub fn is_file(path: impl AsRef<Path>) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    return path.as_ref().is_file();
    #[cfg(target_arch = "wasm32")]
    exists(path)
}

/// The whole of a text file.
pub fn read_to_string(path: impl AsRef<Path>) -> std::io::Result<String> {
    #[cfg(not(target_arch = "wasm32"))]
    return std::fs::read_to_string(path);
    #[cfg(target_arch = "wasm32")]
    {
        let mut text = String::new();
        std::io::Read::read_to_string(&mut File::open(path)?, &mut text)?;
        Ok(text)
    }
}

/// Makes `path` a file of `bytes`, in the place of one that is there.
pub fn write(path: impl AsRef<Path>, bytes: impl AsRef<[u8]>) -> std::io::Result<()> {
    #[cfg(not(target_arch = "wasm32"))]
    return std::fs::write(path, bytes);
    #[cfg(target_arch = "wasm32")]
    {
        let mut file = crate::new_file::NewFile::create(path)?;
        std::io::Write::write_all(&mut file, bytes.as_ref())?;
        file.finish()
    }
}

/// How many bytes an open file has.
pub fn length(file: &mut File) -> std::io::Result<u64> {
    #[cfg(not(target_arch = "wasm32"))]
    return file.metadata().map(|meta| meta.len());
    #[cfg(target_arch = "wasm32")]
    file.length()
}

// Compiled for the tests everywhere, used in WebAssembly.
#[cfg(any(target_arch = "wasm32", test))]
pub mod host {
    use std::cell::RefCell;
    use std::io::{self, Error, ErrorKind, Read, Seek, SeekFrom, Write};
    use std::path::Path;
    use std::rc::Rc;

    /// What a program without a file system needs from the one around it.
    /// The text of an error is for the user.
    pub trait Host {
        /// Up to `length` bytes of a file from byte `offset`, and none at its
        /// end. `None` when there is no such file.
        fn read(
            &self,
            path: &str,
            offset: u64,
            length: usize,
        ) -> std::result::Result<Option<Vec<u8>>, String>;

        /// Starts a new file, and gives the number to write to it with. What
        /// was under its name stays until `close`.
        fn create(&self, path: &str) -> std::result::Result<u32, String>;

        fn write(&self, number: u32, bytes: &[u8]) -> std::result::Result<(), String>;

        /// Ends a new file: puts it under its name, or drops it.
        fn close(&self, number: u32, keep: bool) -> std::result::Result<(), String>;
    }

    thread_local! {
        static HOST: RefCell<Option<Rc<dyn Host>>> = const { RefCell::new(None) };
    }

    pub fn set_host(host: Option<Rc<dyn Host>>) {
        HOST.with(|h| *h.borrow_mut() = host);
    }

    fn host() -> io::Result<Rc<dyn Host>> {
        HOST.with(|h| h.borrow().clone())
            .ok_or_else(|| Error::other("there are no files here"))
    }

    const FIRST: usize = 64 * 1024;
    const MOST: usize = 1024 * 1024;

    /// A file read from the host a piece at a time. Read from front to back
    /// the pieces grow, so that a long file takes few calls; after a jump
    /// they are small again, as a reader of one region needs little.
    #[derive(Debug)]
    pub struct HostFile {
        path: String,
        at: u64,
        piece: Vec<u8>,
        piece_at: u64,
        next: usize,
    }

    impl HostFile {
        pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
            let path = path.as_ref().to_string_lossy().into_owned();
            match host()?.read(&path, 0, 0) {
                Ok(Some(_)) => Ok(Self {
                    path,
                    at: 0,
                    piece: Vec::new(),
                    piece_at: 0,
                    next: FIRST,
                }),
                Ok(None) => Err(Error::new(ErrorKind::NotFound, "there is no such file")),
                Err(reason) => Err(Error::other(reason)),
            }
        }

        fn fetch(&self, offset: u64, length: usize) -> io::Result<Vec<u8>> {
            match host()?.read(&self.path, offset, length) {
                Ok(Some(bytes)) => Ok(bytes),
                Ok(None) => Err(Error::new(
                    ErrorKind::NotFound,
                    format!("'{}' is no longer there", self.path),
                )),
                Err(reason) => Err(Error::other(reason)),
            }
        }

        /// The host is not asked for a length, which an older one could not
        /// tell: it is the first byte that is not there.
        pub(super) fn length(&self) -> io::Result<u64> {
            let is_there = |at: u64| self.fetch(at, 1).map(|b| !b.is_empty());
            if !is_there(0)? {
                return Ok(0);
            }
            let (mut there, mut not) = (0, MOST as u64);
            while is_there(not)? {
                there = not;
                not *= 2;
            }
            while not - there > 1 {
                let middle = there + (not - there) / 2;
                if is_there(middle)? {
                    there = middle;
                } else {
                    not = middle;
                }
            }
            Ok(not)
        }

        fn in_piece(&self) -> Option<usize> {
            let i = usize::try_from(self.at.checked_sub(self.piece_at)?).ok()?;
            (i < self.piece.len()).then_some(i)
        }
    }

    impl Read for HostFile {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if buf.is_empty() {
                return Ok(0);
            }
            if self.in_piece().is_none() {
                let goes_on = self.at == self.piece_at + self.piece.len() as u64;
                self.next = match goes_on && !self.piece.is_empty() {
                    true => (self.next * 2).min(MOST),
                    false => FIRST,
                };
                self.piece = self.fetch(self.at, self.next)?;
                self.piece_at = self.at;
            }
            let Some(i) = self.in_piece() else {
                return Ok(0);
            };
            let n = buf.len().min(self.piece.len() - i);
            buf[..n].copy_from_slice(&self.piece[i..i + n]);
            self.at += n as u64;
            Ok(n)
        }
    }

    impl Seek for HostFile {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            let at = match to {
                SeekFrom::Start(n) => Some(n),
                SeekFrom::Current(n) => self.at.checked_add_signed(n),
                SeekFrom::End(n) => self.length()?.checked_add_signed(n),
            };
            self.at = at.ok_or_else(|| {
                Error::new(
                    ErrorKind::InvalidInput,
                    "a place before the start of the file",
                )
            })?;
            Ok(self.at)
        }
    }

    /// A file being written, as `new_file::NewFile` is where there are files.
    pub struct HostNewFile {
        number: Option<u32>,
    }

    impl HostNewFile {
        pub fn create(path: impl AsRef<Path>) -> io::Result<Self> {
            let number = host()?
                .create(&path.as_ref().to_string_lossy())
                .map_err(Error::other)?;
            Ok(Self {
                number: Some(number),
            })
        }

        /// Puts the file under its name. Without this it is deleted.
        pub fn finish(mut self) -> io::Result<()> {
            match self.number.take() {
                Some(number) => host()?.close(number, true).map_err(Error::other),
                None => Ok(()),
            }
        }
    }

    impl Write for HostNewFile {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let number = self.number.expect("open until finished");
            host()?.write(number, bytes).map_err(Error::other)?;
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Drop for HostNewFile {
        fn drop(&mut self) {
            if let (Some(number), Ok(host)) = (self.number.take(), host()) {
                let _ = host.close(number, false);
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::cell::Cell;
        use std::collections::HashMap;

        #[derive(Default)]
        struct Memory {
            files: RefCell<HashMap<String, Vec<u8>>>,
            open: RefCell<HashMap<u32, (String, Vec<u8>)>>,
            calls: Cell<usize>,
        }

        impl Host for Memory {
            fn read(&self, path: &str, at: u64, n: usize) -> Result<Option<Vec<u8>>, String> {
                self.calls.set(self.calls.get() + 1);
                let files = self.files.borrow();
                Ok(files.get(path).map(|bytes| {
                    let from = (at as usize).min(bytes.len());
                    bytes[from..(from + n).min(bytes.len())].to_vec()
                }))
            }
            fn create(&self, path: &str) -> Result<u32, String> {
                if path == "no" {
                    return Err("not allowed".into());
                }
                let number = self.open.borrow().len() as u32;
                self.open
                    .borrow_mut()
                    .insert(number, (path.to_string(), Vec::new()));
                Ok(number)
            }
            fn write(&self, number: u32, bytes: &[u8]) -> Result<(), String> {
                let mut open = self.open.borrow_mut();
                open.get_mut(&number).unwrap().1.extend_from_slice(bytes);
                Ok(())
            }
            fn close(&self, number: u32, keep: bool) -> Result<(), String> {
                let (path, bytes) = self.open.borrow_mut().remove(&number).unwrap();
                if keep {
                    self.files.borrow_mut().insert(path, bytes);
                }
                Ok(())
            }
        }

        fn memory(files: &[(&str, Vec<u8>)]) -> Rc<Memory> {
            let memory = Rc::new(Memory::default());
            for (name, bytes) in files {
                let mut held = memory.files.borrow_mut();
                held.insert(name.to_string(), bytes.clone());
            }
            set_host(Some(memory.clone()));
            memory
        }

        #[test]
        fn a_file_reads_the_same_as_its_bytes() {
            for size in [0, 1, 5, FIRST - 1, FIRST, FIRST + 1, MOST, 3 * MOST + 7] {
                let bytes: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
                let host = memory(&[("a", bytes.clone())]);
                let mut file = HostFile::open("a").unwrap();
                let mut read = Vec::new();
                file.read_to_end(&mut read).unwrap();
                assert!(read == bytes, "{size} bytes");
                assert!(host.calls.get() < 12, "{} calls", host.calls.get());
                assert_eq!(file.length().unwrap(), size as u64);
                assert_eq!(file.seek(SeekFrom::End(0)).unwrap(), size as u64);
                assert_eq!(file.read(&mut [0; 9]).unwrap(), 0);
                if size > 4 {
                    file.seek(SeekFrom::End(-5)).unwrap();
                    let mut end = [0; 5];
                    file.read_exact(&mut end).unwrap();
                    assert_eq!(end, bytes[size - 5..]);
                    file.seek(SeekFrom::Current(-4)).unwrap();
                    file.read_exact(&mut end[..1]).unwrap();
                    assert_eq!(end[0], bytes[size - 4]);
                }
                assert!(file.seek(SeekFrom::Current(-(MOST as i64) * 9)).is_err());
            }
        }

        #[test]
        fn a_file_that_is_not_there_is_an_error() {
            memory(&[]);
            let error = HostFile::open("a").unwrap_err();
            assert_eq!(error.kind(), ErrorKind::NotFound);
            set_host(None);
            assert!(HostFile::open("a").is_err());
            assert!(HostNewFile::create("a").is_err());
        }

        #[test]
        fn only_a_finished_file_takes_the_place_of_the_old_one() {
            let host = memory(&[("a", b"old".to_vec())]);
            let mut half = HostNewFile::create("a").unwrap();
            half.write_all(b"ha").unwrap();
            drop(half);
            assert_eq!(host.files.borrow()["a"], b"old");
            let mut whole = HostNewFile::create("a").unwrap();
            whole.write_all(b"new").unwrap();
            assert_eq!(host.files.borrow()["a"], b"old");
            whole.finish().unwrap();
            assert_eq!(host.files.borrow()["a"], b"new");
            assert!(host.open.borrow().is_empty());
            let refused = HostNewFile::create("no").err().unwrap();
            assert_eq!(refused.to_string(), "not allowed");
        }
    }
}
