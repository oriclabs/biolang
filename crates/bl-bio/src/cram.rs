//! CRAM: alignments compressed against a reference genome. A read is stored
//! as its differences from the reference, so the reader needs the same FASTA
//! the file was written with (`{reference: "GRCh38.fa"}`), unless the file
//! carries the bases itself (written with `embed_ref` or `no_ref`).
//!
//! Rows are the ones `read_bam` gives. A region (`chr17:7661779-7687538`)
//! reads only the containers the `.crai` index says can hold it, and keeps
//! the reads samtools would: those on that sequence whose alignment overlaps
//! the region, a read without an alignment (placed beside its mate) counting
//! as one base at its position.

use bl_core::disk::{self, File};
use std::io;

use bl_core::bio_rows::named;
use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::{StreamValue, Table, Value};
use noodles_core::region::Interval;
use noodles_core::Region;
use noodles_cram as cram;
use noodles_fasta as fasta;
use noodles_sam as sam;
use sam::alignment::RecordBuf;

use crate::io::{bam_columns, bam_row, resolve_data_path};
use crate::region::{parse_region, region_name, unknown_name};

fn io_error(message: String) -> BioLangError {
    BioLangError::runtime(ErrorKind::IOError, message, None)
}

/// What a CRAM read takes besides the path.
#[derive(Default, Clone)]
pub struct CramOptions {
    /// The FASTA the file was compressed against, indexed (`.fai`).
    pub reference: Option<String>,
    /// `chr1:100-200`, 1-based and both ends included, or `chr1`.
    pub region: Option<String>,
}

/// The reference sequences, looked up by name as the reader needs them. A
/// name it cannot supply is an error the reader passes on, where the
/// library's own lookup would panic.
struct Reference {
    reader: Option<fasta::io::IndexedReader<fasta::io::BufReader<File>>>,
    path: Option<String>,
}

impl fasta::repository::Adapter for Reference {
    fn get(&mut self, name: &[u8]) -> Option<io::Result<fasta::Record>> {
        let name_text = String::from_utf8_lossy(name);
        let Some(reader) = self.reader.as_mut() else {
            return Some(Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!(
                    "{NEEDS_REFERENCE} (it needs {name_text}). Pass the FASTA it was written \
                     with: read_cram(path, {{reference: \"genome.fa\"}})"
                ),
            )));
        };
        let path = self.path.as_deref().unwrap_or("the reference");
        Some(
            reader
                .query(&Region::new(name, ..))
                // Soft-masked (lowercase) reference bases are read as
                // capitals, as htslib reads them: a read matching a masked
                // repeat is not lowercase. CRAM's checksum is taken over
                // capitals, so the check is unchanged.
                .map(|record| {
                    let bases = record.sequence().as_ref().to_ascii_uppercase();
                    fasta::Record::new(record.definition().clone(), bases.into())
                })
                .map_err(|e| {
                    io::Error::new(
                        io::ErrorKind::NotFound,
                        format!(
                            "{NOT_THIS_REFERENCE}: {path} has no sequence {name_text} ({e}). \
                             Use the genome build the file was written with"
                        ),
                    )
                }),
        )
    }
}

/// The reference for a container that stores every base: asked anyway (see
/// `CramReads::read_container`), never read from. noodles-cram indexes into
/// whatever it is given, so each sequence is the contig's length, all N.
/// Should a base ever be taken from it, it would read N, not a wrong base.
struct NoReferenceNeeded {
    lengths: std::collections::HashMap<Vec<u8>, usize>,
}

impl fasta::repository::Adapter for NoReferenceNeeded {
    fn get(&mut self, name: &[u8]) -> Option<io::Result<fasta::Record>> {
        let length = *self.lengths.get(name)?;
        let definition = fasta::record::Definition::new(name.to_vec(), None);
        Some(Ok(fasta::Record::new(
            definition,
            vec![b'N'; length].into(),
        )))
    }
}

const NEEDS_REFERENCE: &str = "this CRAM stores reads as differences from a reference genome";
const NOT_THIS_REFERENCE: &str = "the reference does not match this CRAM";

fn repository(func: &str, reference: Option<&str>) -> Result<fasta::Repository> {
    let Some(reference) = reference else {
        return Ok(fasta::Repository::new(Reference {
            reader: None,
            path: None,
        }));
    };
    let path = resolve_data_path(reference);
    if !disk::exists(&path) {
        return Err(io_error(format!("{func}(): reference not found: {path}")));
    }
    let fai = format!("{path}.fai");
    if !disk::exists(&fai) {
        return Err(io_error(format!(
            "{func}(): the reference needs an index beside it ({fai}). \
             Make one with index_file(\"{path}\") or `samtools faidx`"
        )));
    }
    let reader = crate::region::indexed_fasta(&path)
        .map_err(|e| io_error(format!("{func}(): cannot open reference '{path}': {e}")))?;
    Ok(fasta::Repository::new(Reference {
        reader: Some(reader),
        path: Some(path),
    }))
}

/// A decoding error in words: which part is wrong, and what to do.
fn decode_error(func: &str, e: io::Error) -> BioLangError {
    let text = e.to_string();
    if text.contains("reference sequence checksum mismatch") {
        return io_error(format!(
            "{func}(): {NOT_THIS_REFERENCE}: its bases differ from the ones the file was \
             compressed against (MD5 check). Use the same genome build and version"
        ));
    }
    if text.contains(NEEDS_REFERENCE) || text.contains(NOT_THIS_REFERENCE) {
        return io_error(format!("{func}(): {text}"));
    }
    io_error(format!("{func}(): cannot read the CRAM: {text}"))
}

/// The reads of a CRAM, decoded a container at a time: all of them, or the
/// ones overlapping a region.
struct CramReads {
    func: &'static str,
    reader: cram::io::Reader<File>,
    header: sam::Header,
    repository: fasta::Repository,
    /// The containers to read, by offset, when reading a region.
    containers: Option<std::vec::IntoIter<u64>>,
    /// The sequence and range a region keeps.
    window: Option<(usize, Interval)>,
    ready: std::vec::IntoIter<RecordBuf>,
    finished: bool,
    /// A reference FASTA was given: MD and NM are computed for each mapped
    /// read that lacks them, as samtools does when it decodes a CRAM.
    computes_md: bool,
}

impl CramReads {
    fn open(path: &str, func: &'static str, options: &CramOptions) -> Result<Self> {
        let path = crate::region::existing(path, func)?;
        refuse_other_formats(&path, func)?;
        let repository = repository(func, options.reference.as_deref())?;
        let mut reader = cram::io::reader::Builder::default()
            .set_reference_sequence_repository(repository.clone())
            .build_from_reader(
                File::open(&path)
                    .map_err(|e| io_error(format!("{func}(): cannot open '{path}': {e}")))?,
            );
        let header = reader
            .read_header()
            .map_err(|e| io_error(format!("{func}(): '{path}' is not a readable CRAM: {e}")))?;

        let (containers, window) = match &options.region {
            None => (None, None),
            Some(text) => {
                let region = parse_region(func, text)?;
                let names: Vec<String> = header
                    .reference_sequences()
                    .keys()
                    .map(|n| n.to_string())
                    .collect();
                let name = region_name(&region);
                let Some(id) = names.iter().position(|n| *n == name) else {
                    return Err(unknown_name(func, &name, &names));
                };
                let crai = format!("{path}.crai");
                if !disk::exists(&crai) {
                    return Err(io_error(format!(
                        "{func}(): reading a region needs an index beside the file ({crai}). \
                         Make one with `samtools index {path}`"
                    )));
                }
                let index = File::open(&crai)
                    .and_then(|file| cram::crai::io::Reader::new(file).read_index())
                    .map_err(|e| io_error(format!("{func}(): cannot read index {crai}: {e}")))?;
                let interval = region.interval();
                // One index entry per slice, so a container can be listed
                // more than once: read each once.
                let mut offsets: Vec<u64> = Vec::new();
                for entry in index.iter() {
                    if entry.reference_sequence_id() != Some(id) {
                        continue;
                    }
                    let overlaps = match entry.alignment_start() {
                        Some(start) => {
                            let span = entry.alignment_span().max(1);
                            let end = usize::from(start) + span - 1;
                            match noodles_core::Position::new(end) {
                                Some(end) => interval.intersects((start..=end).into()),
                                None => true,
                            }
                        }
                        None => true,
                    };
                    if overlaps && !offsets.contains(&entry.offset()) {
                        offsets.push(entry.offset());
                    }
                }
                (Some(offsets.into_iter()), Some((id, interval)))
            }
        };

        Ok(Self {
            func,
            reader,
            header,
            repository,
            containers,
            window,
            ready: Vec::new().into_iter(),
            finished: false,
            computes_md: options.reference.is_some(),
        })
    }

    fn reference_names(&self) -> Vec<String> {
        self.header
            .reference_sequences()
            .keys()
            .map(|n| n.to_string())
            .collect()
    }

    /// Decode the next container into `ready`. `false` when there is none.
    fn read_container(&mut self) -> io::Result<bool> {
        use std::io::{Seek, SeekFrom};
        if let Some(containers) = self.containers.as_mut() {
            let Some(offset) = containers.next() else {
                return Ok(false);
            };
            self.reader.get_mut().seek(SeekFrom::Start(offset))?;
        }
        let mut container = cram::io::reader::Container::default();
        if self.reader.read_container(&mut container)? == 0 {
            return Ok(false);
        }
        let compression_header = container.compression_header()?;
        // A slice holding reads of several sequences makes the library look
        // up each read's reference even when the file stores every base
        // (written with no_ref) and needs none. Those lookups are answered
        // with an empty sequence. Whether a reference is needed is not
        // public in noodles-cram 0.90, but its debug form names it; if that
        // ever changes, the answer here is "needed", the safe one, and the
        // multi-sequence no_ref test fails.
        let needs_reference = !format!("{compression_header:?}")
            .contains("external_reference_sequence_is_required: false");
        let repository = if needs_reference {
            self.repository.clone()
        } else {
            let lengths = self
                .header
                .reference_sequences()
                .iter()
                .map(|(name, sequence)| (name.to_vec(), usize::from(sequence.length())))
                .collect();
            fasta::Repository::new(NoReferenceNeeded { lengths })
        };
        let mut reads = Vec::new();
        for slice in container.slices() {
            let slice = slice?;
            let (core, external) = slice.decode_blocks()?;
            let records = slice.records(
                repository.clone(),
                &self.header,
                &compression_header,
                &core,
                &external,
            )?;
            for record in &records {
                let mut read = RecordBuf::try_from_alignment_record(&self.header, record)?;
                // CRAM stores no mapping quality for an unmapped read; htslib
                // reads it as 0, which is what a BAM of the same reads holds.
                if read.flags().is_unmapped() && read.mapping_quality().is_none() {
                    *read.mapping_quality_mut() = sam::alignment::record::MappingQuality::new(0);
                }
                if self.keeps(&read) {
                    reads.push(read);
                }
            }
        }
        self.ready = reads.into_iter();
        Ok(true)
    }

    /// Whether a region keeps `read`: on its sequence and overlapping it.
    fn keeps(&self, read: &RecordBuf) -> bool {
        let Some((id, interval)) = self.window else {
            return true;
        };
        if read.reference_sequence_id() != Some(id) {
            return false;
        }
        let Some(start) = read.alignment_start() else {
            return false;
        };
        let end = read.alignment_end().unwrap_or(start);
        interval.intersects((start..=end).into())
    }

    fn next_read(&mut self) -> Result<Option<RecordBuf>> {
        loop {
            if let Some(mut read) = self.ready.next() {
                if self.computes_md {
                    add_md_nm(&mut read, &self.header, &self.repository);
                }
                return Ok(Some(read));
            }
            if self.finished {
                return Ok(None);
            }
            match self.read_container() {
                Ok(true) => {}
                Ok(false) => {
                    self.finished = true;
                    return Ok(None);
                }
                Err(e) => {
                    self.finished = true;
                    return Err(decode_error(self.func, e));
                }
            }
        }
    }
}

/// MD and NM for a mapped read that has neither, from its bases and the
/// reference, as htslib computes them when it decodes a CRAM (CRAM leaves
/// them out, and samtools view puts them back, MD then NM): MD lists the
/// reference bases where the read differs and those deleted (`^`), NM counts
/// mismatches and inserted and deleted bases. Reference bases are compared
/// as capitals.
fn add_md_nm(read: &mut RecordBuf, header: &sam::Header, repository: &fasta::Repository) {
    use sam::alignment::record::cigar::op::Kind;
    use sam::alignment::record::data::field::Tag;
    use sam::alignment::record_buf::data::field::Value as TagValue;
    if read.flags().is_unmapped() || read.sequence().as_ref().is_empty() {
        return;
    }
    if read.data().get(&Tag::MISMATCHED_POSITIONS).is_some()
        && read.data().get(&Tag::EDIT_DISTANCE).is_some()
    {
        return;
    }
    let (Some(id), Some(start)) = (read.reference_sequence_id(), read.alignment_start()) else {
        return;
    };
    let Some((name, _)) = header.reference_sequences().get_index(id) else {
        return;
    };
    let Some(Ok(reference)) = repository.get(name.as_ref()) else {
        return;
    };
    let reference: &[u8] = reference.as_ref().as_ref();
    let bases = read.sequence().as_ref();
    let (mut rp, mut sp) = (usize::from(start) - 1, 0usize);
    let (mut md, mut run, mut nm) = (String::new(), 0usize, 0i32);
    for op in read.cigar().as_ref() {
        let len = op.len();
        match op.kind() {
            Kind::Match | Kind::SequenceMatch | Kind::SequenceMismatch => {
                for _ in 0..len {
                    let (Some(&r), Some(&s)) = (reference.get(rp), bases.get(sp)) else {
                        return;
                    };
                    let r = r.to_ascii_uppercase();
                    if r == s.to_ascii_uppercase() {
                        run += 1;
                    } else {
                        md.push_str(&run.to_string());
                        md.push(r as char);
                        run = 0;
                        nm += 1;
                    }
                    rp += 1;
                    sp += 1;
                }
            }
            Kind::Insertion => {
                sp += len;
                nm += len as i32;
            }
            Kind::Deletion => {
                md.push_str(&run.to_string());
                md.push('^');
                for _ in 0..len {
                    let Some(&r) = reference.get(rp) else { return };
                    md.push(r.to_ascii_uppercase() as char);
                    rp += 1;
                }
                run = 0;
                nm += len as i32;
            }
            Kind::Skip => rp += len,
            Kind::SoftClip => sp += len,
            Kind::HardClip | Kind::Pad => {}
        }
    }
    md.push_str(&run.to_string());
    let data = read.data_mut();
    if data.get(&Tag::MISMATCHED_POSITIONS).is_none() {
        data.insert(Tag::MISMATCHED_POSITIONS, TagValue::String(md.into()));
    }
    if data.get(&Tag::EDIT_DISTANCE).is_none() {
        data.insert(Tag::EDIT_DISTANCE, TagValue::Int32(nm));
    }
}

/// A BAM, SAM or other file given to a CRAM reader, named; and a CRAM of a
/// version this reader does not read (2.x, the experimental 4.0).
fn refuse_other_formats(path: &str, func: &str) -> Result<()> {
    let mut head = [0u8; 6];
    let read = bl_core::disk::File::open(path)
        .and_then(|mut f| std::io::Read::read(&mut f, &mut head))
        .unwrap_or(0);
    if read == 6 && &head[..4] == b"CRAM" {
        let (major, minor) = (head[4], head[5]);
        if major == 3 {
            return Ok(());
        }
        return Err(io_error(format!(
            "{func}(): '{path}' is CRAM {major}.{minor}; only CRAM 3.0 and 3.1 are read. \
             Convert it with `samtools view -C -T genome.fa --output-fmt-option version=3.0 \
             -o new.cram {path}`"
        )));
    }
    let hint = if read >= 2 && head[0] == 0x1f && head[1] == 0x8b {
        " It looks like a BAM or another gzip file; read a BAM with read_bam()."
    } else if read >= 1 && head[0] == b'@' {
        " It looks like SAM text; read it with read_sam()."
    } else {
        ""
    };
    Err(io_error(format!(
        "{func}(): '{path}' is not a CRAM file (it does not start with \"CRAM\").{hint}"
    )))
}

/// Each read of a CRAM, decoded a container at a time, given to `f`. No
/// reference is given, so a CRAM whose reads need one to decode fails with
/// the message saying so.
pub(crate) fn each_read(
    path: &str,
    func: &'static str,
    mut f: impl FnMut(&sam::alignment::RecordBuf),
) -> Result<()> {
    let mut reads = CramReads::open(path, func, &CramOptions::default())?;
    while let Some(read) = reads.next_read()? {
        f(&read);
    }
    Ok(())
}

/// A CRAM, or the part of it in `options.region`, as SAM text as `samtools
/// view -h` writes it: the header and up to `most` reads (all when 0), how
/// many, whether that is all, and why it stopped early if it did. A program
/// that shows SAM can show a CRAM this way.
pub fn cram_sam_text(
    path: &str,
    options: &CramOptions,
    most: usize,
) -> Result<(String, usize, bool, Option<String>)> {
    use sam::alignment::io::Write as _;
    let mut reads = CramReads::open(path, "read_cram", options)?;
    let mut writer = sam::io::Writer::new(Vec::new());
    writer
        .write_header(&reads.header)
        .map_err(|e| io_error(format!("read_cram(): cannot write the header as SAM: {e}")))?;
    let mut n = 0usize;
    loop {
        let read = match reads.next_read() {
            Ok(Some(read)) => read,
            Ok(None) => break,
            // No read at all (a reference missing, say): the error itself
            Err(e) if n == 0 => return Err(e),
            Err(e) => {
                let text = String::from_utf8_lossy(writer.get_ref()).into_owned();
                return Ok((text, n, false, Some(e.message)));
            }
        };
        if most > 0 && n == most {
            let text = String::from_utf8_lossy(writer.get_ref()).into_owned();
            return Ok((text, n, false, None));
        }
        writer
            .write_alignment_record(&reads.header, &read)
            .map_err(|e| {
                io_error(format!(
                    "read_cram(): cannot write read {} as SAM: {e}",
                    n + 1
                ))
            })?;
        n += 1;
    }
    let text = String::from_utf8_lossy(writer.get_ref()).into_owned();
    Ok((text, n, true, None))
}

/// A CRAM, or the part of it in `options.region`, as the table `read_bam`
/// returns.
pub fn read_cram(path: &str, options: &CramOptions) -> Result<Value> {
    let mut reads = CramReads::open(path, "read_cram", options)?;
    let names = reads.reference_names();
    let mut rows = Vec::new();
    while let Some(read) = reads.next_read()? {
        rows.push(bam_row(&read, &names));
    }
    Ok(Value::Table(Table::new(bam_columns(), rows)))
}

/// The reads of a CRAM as a stream of records, decoded a container at a
/// time. The first container is decoded before the stream is handed back, so
/// a missing or wrong reference is an error here and not an empty stream.
pub fn cram_stream(path: &str, options: &CramOptions) -> Result<Value> {
    let mut reads = CramReads::open(path, "cram", options)?;
    let names = reads.reference_names();
    if let Some(first) = reads.next_read()? {
        let rest = std::mem::take(&mut reads.ready).collect::<Vec<_>>();
        reads.ready = std::iter::once(first)
            .chain(rest)
            .collect::<Vec<_>>()
            .into_iter();
    }
    let label = match &options.region {
        Some(region) => format!("cram:{path}:{region}"),
        None => format!("cram:{path}"),
    };
    let records = std::iter::from_fn(move || reads.next_read().transpose())
        .map(move |read| read.map(|read| named(bam_columns(), bam_row(&read, &names))));
    Ok(Value::Stream(StreamValue::from_results(label, records)))
}
