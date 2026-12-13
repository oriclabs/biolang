//! A BGZF file read block by block, with each block's stated size looked at.
//!
//! The last four bytes of a block say how many bytes it holds, at most 65,536.
//! The decoder trusts them: one wrong bit there asked for a slice past the end
//! of its buffer and ended the program.

use bl_core::disk::File;
use std::io::{BufReader, Error, ErrorKind, Read, Result, Seek, SeekFrom};

const HEADER: usize = 18;
const MOST: u32 = 65_536;

pub(crate) struct Blocks<R> {
    inner: R,
    /// Bytes of the current block read so far, its size, and its ends.
    at: usize,
    size: usize,
    header: [u8; HEADER],
    stated: [u8; 4],
}

/// A BGZF or BAM file as its reader takes it.
pub(crate) type BlockFile = Blocks<BufReader<File>>;

pub(crate) fn block_file(file: File) -> BlockFile {
    Blocks {
        inner: BufReader::new(file),
        at: 0,
        size: 0,
        header: [0; HEADER],
        stated: [0; 4],
    }
}

impl<R> Blocks<R> {
    fn follow(&mut self, mut bytes: &[u8]) -> Result<()> {
        while !bytes.is_empty() {
            if self.at < HEADER {
                let n = bytes.len().min(HEADER - self.at);
                self.header[self.at..self.at + n].copy_from_slice(&bytes[..n]);
                self.at += n;
                bytes = &bytes[n..];
                if self.at == HEADER {
                    self.size =
                        usize::from(u16::from_le_bytes([self.header[16], self.header[17]])) + 1;
                }
                continue;
            }
            // Too small to hold a header and the size: the decoder refuses it.
            if self.size < HEADER + 8 {
                return Ok(());
            }
            let n = bytes.len().min(self.size - self.at);
            for (i, &byte) in bytes[..n].iter().enumerate().skip(n.saturating_sub(4)) {
                if let Some(k) = (self.at + i).checked_sub(self.size - 4) {
                    self.stated[k] = byte;
                }
            }
            self.at += n;
            bytes = &bytes[n..];
            if self.at == self.size {
                let stated = u32::from_le_bytes(self.stated);
                if stated > MOST {
                    return Err(Error::new(
                        ErrorKind::InvalidData,
                        format!("the file is damaged: a block says it holds {stated} bytes, and {MOST} is the most"),
                    ));
                }
                self.at = 0;
            }
        }
        Ok(())
    }
}

impl<R: Read> Read for Blocks<R> {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
        let n = self.inner.read(buf)?;
        self.follow(&buf[..n])?;
        Ok(n)
    }
}

/// BGZF is only ever entered at the start of a block.
impl<R: Seek> Seek for Blocks<R> {
    fn seek(&mut self, to: SeekFrom) -> Result<u64> {
        self.at = 0;
        self.inner.seek(to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(stated: u32, size: usize) -> Vec<u8> {
        let mut b = vec![0u8; size];
        b[16..18].copy_from_slice(&((size - 1) as u16).to_le_bytes());
        b[size - 4..].copy_from_slice(&stated.to_le_bytes());
        b
    }

    #[test]
    fn the_stated_size_is_checked_however_the_bytes_arrive() {
        let good = [block(65_536, 40), block(0, 28), block(7, 300)].concat();
        let bad = [block(65_536, 40), block(65_537, 28)].concat();
        for step in [1, 3, 18, 26, 1000] {
            let pass = |bytes: &[u8]| {
                let mut r = Blocks {
                    inner: bytes,
                    at: 0,
                    size: 0,
                    header: [0; HEADER],
                    stated: [0; 4],
                };
                let mut buf = vec![0; step];
                loop {
                    match r.read(&mut buf) {
                        Ok(0) => return Ok(()),
                        Ok(_) => {}
                        Err(e) => return Err(e.to_string()),
                    }
                }
            };
            assert_eq!(pass(&good), Ok(()));
            assert!(pass(&bad).unwrap_err().contains("65537"));
        }
    }
}
