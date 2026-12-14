//! Reading bigWig: the indexed, compressed form of a coverage or signal track
//! (ChIP-seq, ATAC-seq, RNA-seq), as written by `bedGraphToBigWig`,
//! `wigToBigWig`, deepTools and the genome browsers.
//!
//! A bigWig is its own index: an R-tree over compressed blocks of intervals.
//! A region read walks the tree to the blocks that can hold the region and
//! decompresses only those, so `chr17:7661779-7687538` of a whole-genome
//! track costs a few blocks, not the file.
//!
//! The reader is written here, against the format as UCSC's `bbiFile.h` and
//! the bigWig paper (Kent et al. 2010) describe it, so that reading a track
//! needs no C library and no async runtime. The tests check it against
//! `bigtools`, interval for interval.
//!
//! Intervals come back as the file holds them, bedGraph-style: 0-based start,
//! end excluded. A region is written as everywhere else: 1-based, both ends
//! included.

use bl_core::disk::{self, File};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom, Write};

use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::{RecordMap, StreamValue, Table, Value};

use crate::region::{existing, parse_region, region_name, unknown_name};

const BIGWIG_MAGIC: u32 = 0x888F_FC26;
const BIGBED_MAGIC: u32 = 0x8789_F2EB;
const CHROM_TREE_MAGIC: u32 = 0x78CA_8C91;
const RTREE_MAGIC: u32 = 0x2468_ACE0;

/// No real block or tree node is near this size. A count read from a damaged
/// file must not become an allocation.
const MAX_PIECE: u64 = 256 << 20;

fn io_error(message: String) -> BioLangError {
    BioLangError::runtime(ErrorKind::IOError, message, None)
}

/// A cursor over bytes read from the file, in the file's byte order.
struct Bytes<'a> {
    data: &'a [u8],
    at: usize,
    swapped: bool,
}

impl<'a> Bytes<'a> {
    fn new(data: &'a [u8], swapped: bool) -> Self {
        Bytes {
            data,
            at: 0,
            swapped,
        }
    }

    fn take(&mut self, n: usize) -> std::result::Result<&'a [u8], String> {
        let end = self.at.checked_add(n).filter(|end| *end <= self.data.len());
        let Some(end) = end else {
            return Err(
                "the file ends in the middle of a record: it is cut short or damaged".to_string(),
            );
        };
        let piece = &self.data[self.at..end];
        self.at = end;
        Ok(piece)
    }

    fn array<const N: usize>(&mut self) -> std::result::Result<[u8; N], String> {
        let mut bytes = [0u8; N];
        bytes.copy_from_slice(self.take(N)?);
        // Stored in the writer's byte order; `swapped` says it is not ours
        // read as little-endian.
        if self.swapped {
            bytes.reverse();
        }
        Ok(bytes)
    }

    fn u8(&mut self) -> std::result::Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> std::result::Result<u16, String> {
        Ok(u16::from_le_bytes(self.array()?))
    }
    fn u32(&mut self) -> std::result::Result<u32, String> {
        Ok(u32::from_le_bytes(self.array()?))
    }
    fn u64(&mut self) -> std::result::Result<u64, String> {
        Ok(u64::from_le_bytes(self.array()?))
    }
    fn f32(&mut self) -> std::result::Result<f32, String> {
        Ok(f32::from_le_bytes(self.array()?))
    }
}

/// One interval of the track, by sequence id.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Raw {
    chrom: u32,
    start: u32,
    end: u32,
    value: f32,
}

/// The intervals of one uncompressed data block. A block is a 24-byte header
/// and then items in one of the three wiggle layouts.
fn decode_block(data: &[u8], swapped: bool) -> std::result::Result<Vec<Raw>, String> {
    let mut bytes = Bytes::new(data, swapped);
    let chrom = bytes.u32()?;
    let block_start = bytes.u32()?;
    let _block_end = bytes.u32()?;
    let step = bytes.u32()?;
    let span = bytes.u32()?;
    let kind = bytes.u8()?;
    let _reserved = bytes.u8()?;
    let count = bytes.u16()? as usize;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let (start, end, value) = match kind {
            // bedGraph: each item has its own start and end.
            1 => (bytes.u32()?, bytes.u32()?, bytes.f32()?),
            // variableStep: a start each, one span for the block.
            2 => {
                let start = bytes.u32()?;
                (start, start.saturating_add(span), bytes.f32()?)
            }
            // fixedStep: only values; position follows from the block's start and step.
            3 => {
                let start = block_start.saturating_add((i as u32).saturating_mul(step));
                (start, start.saturating_add(span), bytes.f32()?)
            }
            other => {
                return Err(format!(
                    "a data block has section type {other}, which bigWig does not define"
                ))
            }
        };
        out.push(Raw {
            chrom,
            start,
            end,
            value,
        });
    }
    Ok(out)
}

/// A part of the file to read: where it starts and how long it is.
type Piece = (u64, u64);

/// A query in the file's own terms: sequence id, 0-based start, end excluded.
type Window = (u32, u32, u32);

struct BigWig {
    file: File,
    length: u64,
    swapped: bool,
    /// Sequence names by the id the data blocks use.
    names: HashMap<u32, String>,
    /// Name, id and length, in the file's order.
    chroms: Vec<(String, u32, u32)>,
    index_offset: u64,
    compressed: bool,
    /// The most a block may inflate to: what the header states, where it
    /// states it, and never more than `MAX_PIECE`.
    inflate_limit: u64,
}

impl BigWig {
    fn piece(&mut self, offset: u64, length: u64) -> std::result::Result<Vec<u8>, String> {
        let within = offset
            .checked_add(length)
            .is_some_and(|end| end <= self.length)
            && length <= MAX_PIECE;
        if !within {
            return Err("the file points past its own end: it is cut short or damaged".to_string());
        }
        let mut data = vec![0u8; length as usize];
        self.file
            .seek(SeekFrom::Start(offset))
            .map_err(|e| e.to_string())?;
        self.file.read_exact(&mut data).map_err(|e| e.to_string())?;
        Ok(data)
    }

    fn open(path: &str, func: &str) -> Result<BigWig> {
        let path = existing(path, func)?;
        let fail = |why: String| io_error(format!("{func}(): cannot read '{path}': {why}"));
        let mut file = File::open(&path).map_err(|e| fail(e.to_string()))?;
        let length = disk::length(&mut file).map_err(|e| fail(e.to_string()))?;
        let mut bigwig = BigWig {
            file,
            length,
            swapped: false,
            names: HashMap::new(),
            chroms: Vec::new(),
            index_offset: 0,
            compressed: false,
            inflate_limit: MAX_PIECE,
        };
        let not_bigwig =
            |what: &str| io_error(format!("{func}(): '{path}' is not a bigWig file{what}"));
        if length < 64 {
            return Err(not_bigwig(""));
        }
        let header = bigwig.piece(0, 64).map_err(&fail)?;
        let magic = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
        bigwig.swapped = match magic {
            BIGWIG_MAGIC => false,
            m if m.swap_bytes() == BIGWIG_MAGIC => true,
            m if m == BIGBED_MAGIC || m.swap_bytes() == BIGBED_MAGIC => {
                return Err(not_bigwig(
                    ": it is a bigBed, which holds features, not a signal",
                ))
            }
            _ => return Err(not_bigwig("")),
        };
        let mut bytes = Bytes::new(&header, bigwig.swapped);
        let read = (|| {
            let _magic = bytes.u32()?;
            let _version = bytes.u16()?;
            let _zoom_levels = bytes.u16()?;
            let chrom_tree_offset = bytes.u64()?;
            let _data_offset = bytes.u64()?;
            let index_offset = bytes.u64()?;
            let _field_count = bytes.u16()?;
            let _defined_field_count = bytes.u16()?;
            let _auto_sql_offset = bytes.u64()?;
            let _total_summary_offset = bytes.u64()?;
            let uncompress_buf_size = bytes.u32()?;
            Ok::<_, String>((chrom_tree_offset, index_offset, uncompress_buf_size))
        })();
        let (chrom_tree_offset, index_offset, uncompress_buf_size) = read.map_err(&fail)?;
        bigwig.index_offset = index_offset;
        bigwig.compressed = uncompress_buf_size > 0;
        if bigwig.compressed {
            bigwig.inflate_limit = (uncompress_buf_size as u64).min(MAX_PIECE);
        }
        bigwig.read_chroms(chrom_tree_offset).map_err(&fail)?;
        Ok(bigwig)
    }

    /// The sequence names, ids and lengths, from the B+ tree that holds them.
    fn read_chroms(&mut self, offset: u64) -> std::result::Result<(), String> {
        let header = self.piece(offset, 32)?;
        let mut bytes = Bytes::new(&header, self.swapped);
        if bytes.u32()? != CHROM_TREE_MAGIC {
            return Err(
                "its sequence list is not where the header says: the file is damaged".to_string(),
            );
        }
        let _block_size = bytes.u32()?;
        let key_size = bytes.u32()? as u64;
        let value_size = bytes.u32()? as u64;
        if value_size != 8 || key_size == 0 || key_size > 4096 {
            return Err("its sequence list has an unexpected layout".to_string());
        }
        let mut nodes = vec![offset + 32];
        // A node is read once. A damaged file can point a node at one of its
        // own ancestors; counting steps would follow that loop for millions
        // of reads before giving up.
        let mut visited = HashSet::new();
        while let Some(node) = nodes.pop() {
            if !visited.insert(node) {
                return Err(
                    "its sequence list loops back on itself: the file is damaged".to_string(),
                );
            }
            let head = self.piece(node, 4)?;
            let mut bytes = Bytes::new(&head, self.swapped);
            let is_leaf = bytes.u8()? != 0;
            let _reserved = bytes.u8()?;
            let count = bytes.u16()? as u64;
            let items = self.piece(node + 4, count * (key_size + 8))?;
            let mut bytes = Bytes::new(&items, self.swapped);
            let mut children = Vec::new();
            for _ in 0..count {
                let key = bytes.take(key_size as usize)?;
                if is_leaf {
                    let end = key.iter().position(|b| *b == 0).unwrap_or(key.len());
                    let name = String::from_utf8_lossy(&key[..end]).into_owned();
                    let id = bytes.u32()?;
                    let size = bytes.u32()?;
                    self.names.insert(id, name.clone());
                    self.chroms.push((name, id, size));
                } else {
                    children.push(bytes.u64()?);
                }
            }
            // Popped from the end: push in reverse to visit in file order.
            nodes.extend(children.into_iter().rev());
        }
        self.chroms.sort_by_key(|(_, id, _)| *id);
        Ok(())
    }

    /// The data blocks that can hold intervals of `window`, or every block,
    /// in file order.
    fn blocks(&mut self, window: Option<Window>) -> std::result::Result<Vec<Piece>, String> {
        let header = self.piece(self.index_offset, 48)?;
        let mut bytes = Bytes::new(&header, self.swapped);
        if bytes.u32()? != RTREE_MAGIC {
            return Err("its index is not where the header says: the file is damaged".to_string());
        }
        let overlaps = |start: (u32, u32), end: (u32, u32)| match window {
            None => true,
            // Lexicographic on (sequence, base), as the index is ordered.
            Some((chrom, from, to)) => start < (chrom, to) && end > (chrom, from),
        };
        let mut found = Vec::new();
        let mut nodes = vec![self.index_offset + 48];
        let mut visited = HashSet::new();
        while let Some(node) = nodes.pop() {
            if !visited.insert(node) {
                return Err("its index loops back on itself: the file is damaged".to_string());
            }
            let head = self.piece(node, 4)?;
            let mut bytes = Bytes::new(&head, self.swapped);
            let is_leaf = bytes.u8()? != 0;
            let _reserved = bytes.u8()?;
            let count = bytes.u16()? as u64;
            let items = self.piece(node + 4, count * if is_leaf { 32 } else { 24 })?;
            let mut bytes = Bytes::new(&items, self.swapped);
            let mut children = Vec::new();
            for _ in 0..count {
                let start = (bytes.u32()?, bytes.u32()?);
                let end = (bytes.u32()?, bytes.u32()?);
                let offset = bytes.u64()?;
                if is_leaf {
                    let size = bytes.u64()?;
                    if overlaps(start, end) {
                        found.push((offset, size));
                    }
                } else if overlaps(start, end) {
                    children.push(offset);
                }
            }
            nodes.extend(children.into_iter().rev());
        }
        Ok(found)
    }

    fn block(&mut self, (offset, size): Piece) -> std::result::Result<Vec<Raw>, String> {
        let stored = self.piece(offset, size)?;
        if !self.compressed {
            return decode_block(&stored, self.swapped);
        }
        let mut data = Vec::new();
        // One byte past the limit, so that a block which goes over it is seen
        // to: stopping at the limit would hand back the part that fitted.
        flate2::read::ZlibDecoder::new(&stored[..])
            .take(self.inflate_limit + 1)
            .read_to_end(&mut data)
            .map_err(|e| format!("a data block does not decompress ({e}): the file is damaged"))?;
        if data.len() as u64 > self.inflate_limit {
            return Err(format!(
                "a data block inflates to more than {} bytes, which is larger than the file says a block can be: the file is damaged",
                self.inflate_limit
            ));
        }
        decode_block(&data, self.swapped)
    }
}

/// The intervals of a file or of a window of it, block by block: a block is
/// read and decompressed when the one before it has been handed out.
struct Intervals {
    bigwig: BigWig,
    blocks: std::vec::IntoIter<Piece>,
    window: Option<Window>,
    ready: std::vec::IntoIter<Raw>,
}

impl Iterator for Intervals {
    type Item = std::result::Result<Raw, String>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            for raw in self.ready.by_ref() {
                let wanted = match self.window {
                    None => true,
                    Some((chrom, from, to)) => {
                        raw.chrom == chrom && raw.start < to && raw.end > from
                    }
                };
                if wanted {
                    return Some(Ok(raw));
                }
            }
            let block = self.blocks.next()?;
            match self.bigwig.block(block) {
                Ok(raws) => self.ready = raws.into_iter(),
                Err(why) => {
                    self.blocks = Vec::new().into_iter();
                    return Some(Err(why));
                }
            }
        }
    }
}

/// Open `path` on `region`, checking the file and the sequence name now so
/// that a mistake is an error here and not an empty result later.
fn intervals(path: &str, region: Option<&str>, func: &str) -> Result<Intervals> {
    let mut bigwig = BigWig::open(path, func)?;
    let window = match region {
        None => None,
        Some(text) => {
            let region = parse_region(func, text)?;
            let name = region_name(&region);
            let Some((_, id, size)) = bigwig
                .chroms
                .iter()
                .find(|(known, _, _)| *known == name)
                .cloned()
            else {
                let known: Vec<String> = bigwig
                    .chroms
                    .iter()
                    .map(|(name, _, _)| name.clone())
                    .collect();
                return Err(unknown_name(func, &name, &known));
            };
            let interval = region.interval();
            // 1-based and inclusive in; 0-based with the end excluded here.
            let from = interval
                .start()
                .map(usize::from)
                .unwrap_or(1)
                .saturating_sub(1);
            let to = interval
                .end()
                .map(usize::from)
                .unwrap_or(size as usize)
                .min(size as usize);
            Some((id, from.min(u32::MAX as usize) as u32, to as u32))
        }
    };
    // A region that starts past the end of its sequence holds nothing. Left
    // to the index, its start would come after its end, and a node reaching
    // into the next sequence would match it.
    let empty = matches!(window, Some((_, from, to)) if from >= to);
    let blocks = if empty {
        Vec::new()
    } else {
        bigwig
            .blocks(window)
            .map_err(|why| io_error(format!("{func}(): cannot read '{path}': {why}")))?
    };
    Ok(Intervals {
        bigwig,
        blocks: blocks.into_iter(),
        window,
        ready: Vec::new().into_iter(),
    })
}

/// A stored value as a 64-bit float. bigWig holds 32-bit floats; widened bit
/// for bit, the 0.06792 a track was made from reads back as
/// 0.06791999936103821. The shortest decimal that names the stored float is
/// the number that was written, so that is what is returned.
fn widen(value: f32) -> f64 {
    if !value.is_finite() {
        return value as f64;
    }
    // Written with an exponent into a buffer on the stack: at most 15 bytes,
    // where the plain form of the smallest float runs to 47 and a String for
    // each interval of a whole-genome track is millions of allocations.
    let mut buffer = [0u8; 32];
    let mut rest: &mut [u8] = &mut buffer;
    if write!(rest, "{value:e}").is_err() {
        return value as f64;
    }
    let written = 32 - rest.len();
    std::str::from_utf8(&buffer[..written])
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(value as f64)
}

fn columns() -> Vec<String> {
    ["chrom", "start", "end", "value"]
        .iter()
        .map(|name| name.to_string())
        .collect()
}

/// `read_bigwig(path, region?)`: the intervals as a table of chrom, start,
/// end and value.
pub fn read_bigwig(path: &str, region: Option<&str>) -> Result<Value> {
    let func = "read_bigwig";
    let mut source = intervals(path, region, func)?;
    let mut rows = Vec::new();
    while let Some(next) = source.next() {
        let raw = next.map_err(|why| io_error(format!("{func}(): cannot read '{path}': {why}")))?;
        let chrom = source
            .bigwig
            .names
            .get(&raw.chrom)
            .cloned()
            .unwrap_or_else(|| raw.chrom.to_string());
        rows.push(vec![
            Value::Str(chrom),
            Value::Int(raw.start as i64),
            Value::Int(raw.end as i64),
            Value::Float(widen(raw.value)),
        ]);
    }
    Ok(Value::Table(Table::new(columns(), rows)))
}

/// `bigwig(path, region?)`: the same intervals as a stream of records, read
/// a block at a time, for a track too large to hold as a table.
pub fn bigwig_stream(path: &str, region: Option<&str>) -> Result<Value> {
    let mut source = intervals(path, region, "bigwig")?;
    let label = match region {
        Some(region) => format!("bigwig:{path}:{region}"),
        None => format!("bigwig:{path}"),
    };
    let file = path.to_string();
    let records = std::iter::from_fn(move || {
        let raw = match source.next()? {
            Ok(raw) => raw,
            Err(why) => {
                return Some(Err(io_error(format!(
                    "bigwig(): cannot read '{file}': {why}"
                ))))
            }
        };
        let chrom = source
            .bigwig
            .names
            .get(&raw.chrom)
            .cloned()
            .unwrap_or_else(|| raw.chrom.to_string());
        let mut record = RecordMap::with_capacity(4);
        record.insert("chrom".to_string(), Value::Str(chrom));
        record.insert("start".to_string(), Value::Int(raw.start as i64));
        record.insert("end".to_string(), Value::Int(raw.end as i64));
        record.insert("value".to_string(), Value::Float(widen(raw.value)));
        Some(Ok(Value::Record(record.into())))
    });
    Ok(Value::Stream(StreamValue::from_results(label, records)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(kind: u8, start: u32, end: u32, step: u32, span: u32, count: u16) -> Vec<u8> {
        let mut block = Vec::new();
        for field in [7u32, start, end, step, span] {
            block.extend_from_slice(&field.to_le_bytes());
        }
        block.push(kind);
        block.push(0);
        block.extend_from_slice(&count.to_le_bytes());
        block
    }

    fn raw(start: u32, end: u32, value: f32) -> Raw {
        Raw {
            chrom: 7,
            start,
            end,
            value,
        }
    }

    #[test]
    fn the_three_wiggle_layouts_decode_to_the_same_kind_of_interval() {
        let mut bedgraph = header(1, 10, 40, 0, 0, 2);
        for (start, end, value) in [(10u32, 20u32, 1.5f32), (25, 40, -2.0)] {
            bedgraph.extend_from_slice(&start.to_le_bytes());
            bedgraph.extend_from_slice(&end.to_le_bytes());
            bedgraph.extend_from_slice(&value.to_le_bytes());
        }
        assert_eq!(
            decode_block(&bedgraph, false).unwrap(),
            [raw(10, 20, 1.5), raw(25, 40, -2.0)]
        );

        let mut variable = header(2, 100, 205, 0, 5, 2);
        for (start, value) in [(100u32, 3.0f32), (200, 4.25)] {
            variable.extend_from_slice(&start.to_le_bytes());
            variable.extend_from_slice(&value.to_le_bytes());
        }
        assert_eq!(
            decode_block(&variable, false).unwrap(),
            [raw(100, 105, 3.0), raw(200, 205, 4.25)]
        );

        let mut fixed = header(3, 1000, 1060, 25, 10, 3);
        for value in [0.5f32, 0.75, 1.0] {
            fixed.extend_from_slice(&value.to_le_bytes());
        }
        assert_eq!(
            decode_block(&fixed, false).unwrap(),
            [
                raw(1000, 1010, 0.5),
                raw(1025, 1035, 0.75),
                raw(1050, 1060, 1.0)
            ]
        );
    }

    #[test]
    fn a_block_from_a_big_endian_writer_reads_the_same() {
        let mut block = Vec::new();
        for field in [7u32, 10, 20, 0, 0] {
            block.extend_from_slice(&field.to_be_bytes());
        }
        block.push(1);
        block.push(0);
        block.extend_from_slice(&1u16.to_be_bytes());
        block.extend_from_slice(&10u32.to_be_bytes());
        block.extend_from_slice(&20u32.to_be_bytes());
        block.extend_from_slice(&1.5f32.to_be_bytes());
        assert_eq!(decode_block(&block, true).unwrap(), [raw(10, 20, 1.5)]);
    }

    #[test]
    fn a_block_cut_short_or_of_an_unknown_type_is_an_error() {
        let mut short = header(1, 10, 40, 0, 0, 2);
        short.extend_from_slice(&10u32.to_le_bytes());
        assert!(decode_block(&short, false)
            .unwrap_err()
            .contains("cut short"));
        assert!(decode_block(&header(9, 0, 0, 0, 0, 1), false)
            .unwrap_err()
            .contains("section type 9"));
        assert!(decode_block(&[1, 2, 3], false).is_err());
    }

    #[test]
    fn a_region_past_the_end_of_its_sequence_reads_no_blocks() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/data/bigwig/track.bw"
        );
        // chr1 is far shorter than this. The window used to come out with its
        // start after its end, which every index node reaching into the next
        // sequence then matched.
        for region in ["chr1:900000-900100", "chr1:900000", "chr2:5000000-5000001"] {
            let source = intervals(path, Some(region), "test").unwrap();
            assert_eq!(source.blocks.len(), 0, "{region}");
        }
        assert!(
            intervals(path, Some("chr1:1-500"), "test")
                .unwrap()
                .blocks
                .len()
                > 0
        );
    }

    #[test]
    fn widening_agrees_with_the_shortest_decimal_at_the_extremes() {
        for value in [
            f32::MAX,
            f32::MIN,
            f32::MIN_POSITIVE,
            1.0e-45,
            0.0,
            -0.0,
            0.1,
            16777217.0,
            3.4028e38,
        ] {
            let slow: f64 = value.to_string().parse().unwrap();
            assert_eq!(widen(value).to_bits(), slow.to_bits(), "{value:e}");
        }
    }

    #[test]
    fn a_value_reads_back_as_the_decimal_it_was_written_as() {
        assert_eq!(widen(0.06792), 0.06792);
        assert_eq!(widen(624.875), 624.875);
        assert_eq!(widen(-1.0e-7), -1.0e-7);
        assert!(widen(f32::NAN).is_nan());
        assert_eq!(widen(f32::INFINITY), f64::INFINITY);
    }
}
