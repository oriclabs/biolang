//! mzML, the HUPO-PSI format for mass spectrometry data (proteomics and
//! metabolomics), as ProteoWizard's msconvert and most instrument software
//! write it.
//!
//! [`parse_mzml_spectra`] gives one row per spectrum: its header (MS level,
//! retention time in seconds, polarity, precursor, activation...) and, unless
//! asked not to, its peaks as `mz` and `intensity` lists, with any further
//! arrays (charge, ion mobility...) as more list columns.
//! [`parse_mzml_chromatograms`] gives one row per chromatogram (TIC, SRM
//! transitions...). Column names follow R's mzR/MSnbase where it has one.
//!
//! Arrays may be 32- or 64-bit floats or integers, uncompressed, zlib, or
//! MS-Numpress (linear, pic, slof, each optionally followed by zlib).
//! Parameters shared through `referenceableParamGroup`s are applied where
//! they are referenced. A gzipped file (`.mzML.gz`) is read directly.
//!
//! The XML is streamed, and peaks are decoded only for the spectra kept. The
//! parser works on bytes and is WASM-safe.

use bl_core::error::{BioLangError, Result};
use bl_core::value::{Table, Value};
use quick_xml::events::{BytesStart, Event};
use std::collections::HashMap;

fn bad(func: &str, message: impl std::fmt::Display) -> BioLangError {
    BioLangError::type_error(format!("{func}(): {message}"), None)
}

/// Which spectra to keep and whether to decode their peaks.
#[derive(Debug, Clone, Default)]
pub struct SpectrumOptions {
    /// Keep only these MS levels (all when empty).
    pub ms_levels: Vec<i64>,
    /// Decode the binary arrays.
    pub peaks: bool,
}

#[derive(Debug, Clone)]
struct Param {
    accession: String,
    name: String,
    value: String,
    unit: String,
}

/// What a `cvParam` describes, from the elements around it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owner {
    Group,
    Array,
    PrecursorWindow,
    ProductWindow,
    SelectedIon,
    Activation,
    Scan,
    Spectrum,
    Chromatogram,
    Elsewhere,
}

#[derive(Default)]
struct ArrayState {
    kind: Option<String>,
    minutes: bool,
    dtype: Option<&'static str>,
    zlib: bool,
    numpress: Option<&'static str>,
    unsupported: Option<String>,
    length: Option<usize>,
    text: Vec<u8>,
}

#[derive(Default)]
struct Record {
    index: Option<i64>,
    id: String,
    length: Option<usize>,
    ms_level: Option<i64>,
    rt: Option<f64>,
    polarity: Option<&'static str>,
    centroided: Option<bool>,
    tic: Option<f64>,
    base_peak_mz: Option<f64>,
    base_peak_intensity: Option<f64>,
    low_mz: Option<f64>,
    high_mz: Option<f64>,
    filter: Option<String>,
    injection_time: Option<f64>,
    precursor_scan: Option<i64>,
    precursor_mz: Option<f64>,
    precursor_charge: Option<i64>,
    precursor_intensity: Option<f64>,
    isolation_mz: Option<f64>,
    isolation_lower: Option<f64>,
    isolation_upper: Option<f64>,
    activation: Vec<String>,
    collision_energy: Option<f64>,
    product_mz: Option<f64>,
    chromatogram_kind: Option<String>,
    arrays: Vec<(String, Vec<f64>)>,
    scans_seen: usize,
    precursors_seen: usize,
    ions_seen: usize,
}

/// The scan number in a native ID such as
/// `controllerType=0 controllerNumber=1 scan=19`.
fn scan_number(id: &str) -> Option<i64> {
    id.split_whitespace()
        .find_map(|part| part.strip_prefix("scan="))
        .and_then(|n| n.parse().ok())
}

fn number(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|x| x.is_finite())
}

fn attribute(e: &BytesStart, key: &[u8]) -> Option<String> {
    e.attributes().flatten().find_map(|a| {
        (a.key.local_name().as_ref().as_bytes() == key).then(|| {
            match quick_xml::escape::unescape(&a.value) {
                Ok(v) => v.into_owned(),
                Err(_) => a.value.clone().into_owned(),
            }
        })
    })
}

/// The short name of an activation method, as search engines report them.
fn activation_name(accession: &str, name: &str) -> String {
    match accession {
        "MS:1000133" => "CID",
        "MS:1000422" => "HCD",
        "MS:1000598" => "ETD",
        "MS:1000250" => "ECD",
        "MS:1000599" => "PQD",
        "MS:1000262" => "IRMPD",
        "MS:1002631" => "EThcD",
        "MS:1003182" => "ETciD",
        "MS:1003246" => "UVPD",
        "MS:1000435" => "PSD",
        _ => name,
    }
    .to_string()
}

/// A column name for a data array: `mz`, `intensity`, `time`, or the array's
/// name without " array" (`charge`, `mean_inverse_reduced_ion_mobility`).
fn array_column(param: &Param) -> String {
    match param.accession.as_str() {
        "MS:1000514" => return "mz".into(),
        "MS:1000515" => return "intensity".into(),
        "MS:1000595" => return "time".into(),
        _ => {}
    }
    let name = if param.accession == "MS:1000786" && !param.value.is_empty() {
        param.value.as_str()
    } else {
        param.name.trim_end_matches(" array")
    };
    let mut out = String::new();
    for c in name.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    out.trim_matches('_').to_string()
}

struct Parser {
    func: &'static str,
    options: SpectrumOptions,
    groups: HashMap<String, Vec<Param>>,
    group: Option<(String, Vec<Param>)>,
    stack: Vec<Vec<u8>>,
    record: Option<Record>,
    array: Option<ArrayState>,
    in_binary: bool,
    spectra: Vec<Record>,
    chromatograms: Vec<Record>,
    want_chromatograms: bool,
    seen_mzml: bool,
}

impl Parser {
    fn owner(&self) -> Owner {
        for name in self.stack.iter().rev() {
            match name.as_slice() {
                b"referenceableParamGroup" => return Owner::Group,
                b"binaryDataArray" => return Owner::Array,
                b"selectedIon" => return Owner::SelectedIon,
                b"activation" => return Owner::Activation,
                b"isolationWindow" => {
                    let product = self.stack.iter().any(|n| n.as_slice() == b"product");
                    return if product && !self.stack.iter().any(|n| n.as_slice() == b"precursor") {
                        Owner::ProductWindow
                    } else {
                        Owner::PrecursorWindow
                    };
                }
                b"scanWindow" | b"scanWindowList" | b"precursor" | b"product" => {
                    return Owner::Elsewhere
                }
                b"scan" => return Owner::Scan,
                b"spectrum" => return Owner::Spectrum,
                b"chromatogram" => return Owner::Chromatogram,
                _ => {}
            }
        }
        Owner::Elsewhere
    }

    /// Whether the spectrum being read is kept, as far as is known yet.
    fn keeping(&self) -> bool {
        let Some(record) = &self.record else {
            return false;
        };
        if record.chromatogram_kind.is_some() || self.stack.iter().any(|n| n == b"chromatogram") {
            return self.want_chromatograms;
        }
        self.options.ms_levels.is_empty()
            || record
                .ms_level
                .is_some_and(|l| self.options.ms_levels.contains(&l))
    }

    fn param(&mut self, p: Param) -> Result<()> {
        let owner = self.owner();
        if owner == Owner::Group {
            if let Some((_, params)) = &mut self.group {
                params.push(p);
            }
            return Ok(());
        }
        if owner == Owner::Array {
            if let Some(a) = &mut self.array {
                array_param(a, &p);
            }
            return Ok(());
        }
        let Some(r) = &mut self.record else {
            return Ok(());
        };
        let x = number(&p.value);
        match owner {
            Owner::Spectrum | Owner::Chromatogram => match p.accession.as_str() {
                "MS:1000511" => r.ms_level = x.map(|v| v as i64),
                "MS:1000130" => r.polarity = Some("+"),
                "MS:1000129" => r.polarity = Some("-"),
                "MS:1000127" => r.centroided = Some(true),
                "MS:1000128" => r.centroided = Some(false),
                "MS:1000285" => r.tic = x,
                "MS:1000504" => r.base_peak_mz = x,
                "MS:1000505" => r.base_peak_intensity = x,
                "MS:1000528" => r.low_mz = x,
                "MS:1000527" => r.high_mz = x,
                // The spec puts these on the scan; some writers (psims) put
                // them on the spectrum.
                "MS:1000512" if r.filter.is_none() => r.filter = Some(p.value.clone()),
                "MS:1000927" if r.injection_time.is_none() => r.injection_time = x,
                _ if owner == Owner::Chromatogram && p.name.ends_with("chromatogram") => {
                    r.chromatogram_kind = Some(p.name.clone());
                }
                _ => {}
            },
            Owner::Scan if r.scans_seen == 1 => match p.accession.as_str() {
                "MS:1000016" => {
                    let minutes = p.unit == "minute" || p.unit == "UO:0000031";
                    r.rt = x.map(|v| if minutes { v * 60.0 } else { v });
                }
                "MS:1000512" => r.filter = Some(p.value.clone()),
                "MS:1000927" => r.injection_time = x,
                _ => {}
            },
            Owner::PrecursorWindow if r.precursors_seen == 1 => match p.accession.as_str() {
                "MS:1000827" => r.isolation_mz = x,
                "MS:1000828" => r.isolation_lower = x,
                "MS:1000829" => r.isolation_upper = x,
                _ => {}
            },
            Owner::ProductWindow => {
                if p.accession == "MS:1000827" {
                    r.product_mz = x;
                }
            }
            Owner::SelectedIon if r.precursors_seen == 1 && r.ions_seen == 1 => {
                match p.accession.as_str() {
                    "MS:1000744" => r.precursor_mz = x,
                    "MS:1000041" => r.precursor_charge = x.map(|v| v as i64),
                    "MS:1000042" => r.precursor_intensity = x,
                    _ => {}
                }
            }
            Owner::Activation if r.precursors_seen == 1 => {
                if p.accession == "MS:1000045" {
                    r.collision_energy = x;
                } else if p.value.is_empty() {
                    r.activation.push(activation_name(&p.accession, &p.name));
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn start(&mut self, e: &BytesStart, empty: bool) -> Result<()> {
        let name = e.local_name().as_ref().as_bytes().to_vec();
        match name.as_slice() {
            b"mzML" => self.seen_mzml = true,
            b"mzXML" => {
                return Err(bad(
                    self.func,
                    "this is an mzXML file; convert it to mzML (msconvert does)",
                ))
            }
            b"cvParam" => {
                let p = Param {
                    accession: attribute(e, b"accession").unwrap_or_default(),
                    name: attribute(e, b"name").unwrap_or_default(),
                    value: attribute(e, b"value").unwrap_or_default(),
                    unit: attribute(e, b"unitName")
                        .or_else(|| attribute(e, b"unitAccession"))
                        .unwrap_or_default(),
                };
                self.param(p)?;
            }
            b"referenceableParamGroup" => {
                self.group = Some((attribute(e, b"id").unwrap_or_default(), Vec::new()));
            }
            b"referenceableParamGroupRef" => {
                let id = attribute(e, b"ref").unwrap_or_default();
                let params = self.groups.get(&id).cloned().ok_or_else(|| {
                    bad(
                        self.func,
                        format!("parameter group '{id}' is used but never defined"),
                    )
                })?;
                for p in params {
                    self.param(p)?;
                }
            }
            b"spectrum" | b"chromatogram" => {
                self.record = Some(Record {
                    index: attribute(e, b"index").and_then(|v| v.parse().ok()),
                    id: attribute(e, b"id").unwrap_or_default(),
                    length: attribute(e, b"defaultArrayLength").and_then(|v| v.parse().ok()),
                    ..Record::default()
                });
            }
            b"scan" => {
                if let Some(r) = &mut self.record {
                    r.scans_seen += 1;
                }
            }
            b"precursor" => {
                if let Some(r) = &mut self.record {
                    r.precursors_seen += 1;
                    if r.precursors_seen == 1 {
                        r.precursor_scan = attribute(e, b"spectrumRef")
                            .as_deref()
                            .and_then(scan_number);
                    }
                }
            }
            b"selectedIon" => {
                if let Some(r) = &mut self.record {
                    if r.precursors_seen == 1 {
                        r.ions_seen += 1;
                    }
                }
            }
            b"binaryDataArray" => {
                self.array = Some(ArrayState {
                    length: attribute(e, b"arrayLength").and_then(|v| v.parse().ok()),
                    ..ArrayState::default()
                });
            }
            b"binary" => self.in_binary = !empty,
            _ => {}
        }
        if !empty {
            self.stack.push(name);
        }
        Ok(())
    }

    fn end(&mut self, name: &[u8]) -> Result<()> {
        self.stack.pop();
        match name {
            b"referenceableParamGroup" => {
                if let Some((id, params)) = self.group.take() {
                    self.groups.insert(id, params);
                }
            }
            b"binary" => self.in_binary = false,
            b"binaryDataArray" => {
                let array = self.array.take().unwrap_or_default();
                let decode = self.keeping()
                    && (self.options.peaks || self.stack.iter().any(|n| n == b"chromatogram"));
                if decode {
                    let length = array.length.or(self.record.as_ref().and_then(|r| r.length));
                    if let Some((column, values)) = decode_array(self.func, array, length)? {
                        if let Some(r) = &mut self.record {
                            r.arrays.push((column, values));
                        }
                    }
                }
            }
            b"spectrum" => {
                if self.keeping() && !self.want_chromatograms {
                    if let Some(r) = self.record.take() {
                        self.spectra.push(r);
                    }
                }
                self.record = None;
            }
            b"chromatogram" => {
                if let Some(r) = self.record.take() {
                    if self.want_chromatograms {
                        self.chromatograms.push(r);
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}

fn array_param(a: &mut ArrayState, p: &Param) {
    match p.accession.as_str() {
        "MS:1000521" => a.dtype = Some("f32"),
        "MS:1000523" => a.dtype = Some("f64"),
        "MS:1000519" => a.dtype = Some("i32"),
        "MS:1000522" => a.dtype = Some("i64"),
        "MS:1001479" => a.dtype = Some("text"),
        "MS:1000576" => {}
        "MS:1000574" => a.zlib = true,
        "MS:1002312" => a.numpress = Some("linear"),
        "MS:1002313" => a.numpress = Some("pic"),
        "MS:1002314" => a.numpress = Some("slof"),
        "MS:1002746" => (a.numpress, a.zlib) = (Some("linear"), true),
        "MS:1002747" => (a.numpress, a.zlib) = (Some("pic"), true),
        "MS:1002748" => (a.numpress, a.zlib) = (Some("slof"), true),
        _ if p.name.contains("compression") => {
            a.unsupported = Some(format!("{} ({})", p.name, p.accession));
        }
        _ if p.name.ends_with(" array") || p.accession == "MS:1000786" => {
            a.kind = Some(array_column(p));
            a.minutes = p.unit == "minute" || p.unit == "UO:0000031";
        }
        _ => {}
    }
}

fn decode_array(
    func: &str,
    a: ArrayState,
    length: Option<usize>,
) -> Result<Option<(String, Vec<f64>)>> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let Some(kind) = a.kind else {
        return Ok(None);
    };
    if a.dtype == Some("text") {
        return Ok(None);
    }
    if let Some(what) = a.unsupported {
        return Err(bad(
            func,
            format!("arrays compressed with {what} are not supported yet"),
        ));
    }
    let text: Vec<u8> = a
        .text
        .into_iter()
        .filter(|c| !c.is_ascii_whitespace())
        .collect();
    let mut bytes = STANDARD
        .decode(&text)
        .map_err(|e| bad(func, format!("the {kind} array is not valid base64: {e}")))?;
    if a.zlib && !bytes.is_empty() {
        bytes = inflate(func, &bytes, &kind)?;
    }
    let corrupt = |what: &str| bad(func, format!("the {kind} array is damaged ({what})"));
    let mut values = match a.numpress {
        Some("linear") => numpress::linear(&bytes).map_err(corrupt)?,
        Some("pic") => numpress::pic(&bytes).map_err(corrupt)?,
        Some("slof") => numpress::slof(&bytes).map_err(corrupt)?,
        _ => {
            let width = match a.dtype {
                Some("f32") | Some("i32") => 4,
                Some("f64") | Some("i64") => 8,
                _ => return Err(bad(func, format!("the {kind} array has no number type"))),
            };
            if bytes.len() % width != 0 {
                return Err(corrupt("its length is not a whole number of values"));
            }
            bytes
                .chunks_exact(width)
                .map(|c| match a.dtype {
                    Some("f32") => f32::from_le_bytes(c.try_into().unwrap()) as f64,
                    Some("f64") => f64::from_le_bytes(c.try_into().unwrap()),
                    Some("i32") => i32::from_le_bytes(c.try_into().unwrap()) as f64,
                    _ => i64::from_le_bytes(c.try_into().unwrap()) as f64,
                })
                .collect::<Vec<f64>>()
        }
    };
    if let Some(n) = length {
        if values.len() > n {
            values.truncate(n);
        }
    }
    if a.minutes {
        for v in &mut values {
            *v *= 60.0;
        }
    }
    Ok(Some((kind, values)))
}

#[cfg(feature = "zlib")]
fn inflate(func: &str, bytes: &[u8], kind: &str) -> Result<Vec<u8>> {
    use std::io::Read;
    let mut out = Vec::new();
    flate2::read::ZlibDecoder::new(bytes)
        .read_to_end(&mut out)
        .map_err(|e| bad(func, format!("the {kind} array does not decompress: {e}")))?;
    Ok(out)
}

#[cfg(not(feature = "zlib"))]
fn inflate(func: &str, _bytes: &[u8], _kind: &str) -> Result<Vec<u8>> {
    Err(bad(
        func,
        "this build of BioLang cannot decompress zlib arrays",
    ))
}

#[cfg(feature = "zlib")]
fn gunzip(func: &str, bytes: &[u8]) -> Result<Vec<u8>> {
    use std::io::Read;
    let mut out = Vec::new();
    flate2::read::MultiGzDecoder::new(bytes)
        .read_to_end(&mut out)
        .map_err(|e| bad(func, format!("the gzipped file does not decompress: {e}")))?;
    Ok(out)
}

#[cfg(not(feature = "zlib"))]
fn gunzip(func: &str, _bytes: &[u8]) -> Result<Vec<u8>> {
    Err(bad(func, "this build of BioLang cannot read gzipped files"))
}

fn parse(
    func: &'static str,
    bytes: &[u8],
    options: SpectrumOptions,
    want_chromatograms: bool,
) -> Result<(Vec<Record>, Vec<Record>)> {
    let unzipped;
    let bytes = if bytes.starts_with(&[0x1f, 0x8b]) {
        unzipped = gunzip(func, bytes)?;
        &unzipped[..]
    } else {
        bytes
    };
    let mut reader = quick_xml::Reader::from_reader(bytes);
    let mut p = Parser {
        func,
        options,
        groups: HashMap::new(),
        group: None,
        stack: Vec::new(),
        record: None,
        array: None,
        in_binary: false,
        spectra: Vec::new(),
        chromatograms: Vec::new(),
        want_chromatograms,
        seen_mzml: false,
    };
    loop {
        let event = reader.read_event().map_err(|e| {
            bad(
                func,
                format!(
                    "the XML is malformed at byte {}: {e}",
                    reader.buffer_position()
                ),
            )
        })?;
        match event {
            Event::Start(e) => p.start(&e, false)?,
            Event::Empty(e) => p.start(&e, true)?,
            Event::End(e) => p.end(e.local_name().as_ref().as_bytes())?,
            Event::Text(t) if p.in_binary => {
                if let Some(a) = &mut p.array {
                    a.text.extend_from_slice(t.into_inner().as_bytes());
                }
            }
            // A cut between two tags is whole XML up to there.
            Event::Eof => match p.stack.iter().position(|n| n == b"mzML") {
                Some(_) => {
                    let open = p
                        .stack
                        .last()
                        .map(|n| String::from_utf8_lossy(n).into_owned());
                    return Err(bad(
                        func,
                        format!(
                            "the file ends inside <{}>; it is cut short or damaged",
                            open.unwrap_or_default()
                        ),
                    ));
                }
                None => break,
            },
            _ => {}
        }
        if !p.seen_mzml && p.stack.len() > 1 {
            break;
        }
    }
    if !p.seen_mzml {
        return Err(bad(func, "not an mzML file"));
    }
    Ok((p.spectra, p.chromatograms))
}

fn opt_f(x: Option<f64>) -> Value {
    x.map_or(Value::Nil, Value::Float)
}

fn opt_i(x: Option<i64>) -> Value {
    x.map_or(Value::Nil, Value::Int)
}

fn list(values: Vec<f64>) -> Value {
    Value::List(
        values
            .into_iter()
            .map(Value::Float)
            .collect::<Vec<_>>()
            .into(),
    )
}

/// One row per spectrum, in file order.
pub fn parse_mzml_spectra(bytes: &[u8], options: SpectrumOptions) -> Result<Table> {
    let peaks = options.peaks;
    let (spectra, _) = parse("read_mzml", bytes, options, false)?;
    let mut columns: Vec<String> = [
        "index",
        "id",
        "scan",
        "ms_level",
        "rt",
        "polarity",
        "centroided",
        "n_peaks",
        "tic",
        "base_peak_mz",
        "base_peak_intensity",
        "low_mz",
        "high_mz",
        "filter",
        "injection_time",
        "precursor_scan",
        "precursor_mz",
        "precursor_charge",
        "precursor_intensity",
        "isolation_mz",
        "isolation_low",
        "isolation_high",
        "activation",
        "collision_energy",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let fixed = columns.len();
    // Arrays in the order they first appear; mz and intensity first.
    if peaks {
        columns.push("mz".into());
        columns.push("intensity".into());
        for r in &spectra {
            for (name, _) in &r.arrays {
                if !columns[fixed..].contains(name) {
                    columns.push(name.clone());
                }
            }
        }
    }
    let rows = spectra
        .into_iter()
        .map(|mut r| {
            let target = r.isolation_mz;
            let mut row = vec![
                opt_i(r.index),
                Value::Str(r.id.clone()),
                opt_i(scan_number(&r.id)),
                opt_i(r.ms_level),
                opt_f(r.rt),
                r.polarity.map_or(Value::Nil, |p| Value::Str(p.into())),
                r.centroided.map_or(Value::Nil, Value::Bool),
                opt_i(r.length.map(|n| n as i64)),
                opt_f(r.tic),
                opt_f(r.base_peak_mz),
                opt_f(r.base_peak_intensity),
                opt_f(r.low_mz),
                opt_f(r.high_mz),
                r.filter.take().map_or(Value::Nil, Value::Str),
                opt_f(r.injection_time),
                opt_i(r.precursor_scan),
                opt_f(r.precursor_mz.or(target)),
                opt_i(r.precursor_charge),
                opt_f(r.precursor_intensity),
                opt_f(target),
                opt_f(target.zip(r.isolation_lower).map(|(t, l)| t - l)),
                opt_f(target.zip(r.isolation_upper).map(|(t, u)| t + u)),
                if r.activation.is_empty() {
                    Value::Nil
                } else {
                    Value::Str(r.activation.join("+"))
                },
                opt_f(r.collision_energy),
            ];
            if peaks {
                for name in &columns[fixed..] {
                    let found = r.arrays.iter().position(|(n, _)| n == name);
                    row.push(match found {
                        Some(i) => list(std::mem::take(&mut r.arrays[i].1)),
                        None if name == "mz" || name == "intensity" => list(Vec::new()),
                        None => Value::Nil,
                    });
                }
            }
            row
        })
        .collect();
    Ok(Table::new(columns, rows))
}

/// One row per chromatogram: TIC, base peak, SRM transitions...
pub fn parse_mzml_chromatograms(bytes: &[u8]) -> Result<Table> {
    let options = SpectrumOptions {
        ms_levels: Vec::new(),
        peaks: false,
    };
    let (_, chromatograms) = parse("mzml_chromatograms", bytes, options, true)?;
    let columns = [
        "index",
        "id",
        "kind",
        "polarity",
        "precursor_mz",
        "product_mz",
        "time",
        "intensity",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let rows = chromatograms
        .into_iter()
        .map(|mut r| {
            let mut take = |name: &str| {
                r.arrays
                    .iter_mut()
                    .find(|(n, _)| n == name)
                    .map(|(_, v)| list(std::mem::take(v)))
                    .unwrap_or_else(|| list(Vec::new()))
            };
            let time = take("time");
            let intensity = take("intensity");
            vec![
                opt_i(r.index),
                Value::Str(r.id.clone()),
                r.chromatogram_kind.take().map_or(Value::Nil, Value::Str),
                r.polarity.map_or(Value::Nil, |p| Value::Str(p.into())),
                opt_f(r.isolation_mz),
                opt_f(r.product_mz),
                time,
                intensity,
            ]
        })
        .collect();
    Ok(Table::new(columns, rows))
}

/// MS-Numpress decoders, ported from the reference implementation
/// (ms-numpress, `MSNumpress.cpp`, Apache-2.0).
mod numpress {
    type R<T> = Result<T, &'static str>;

    fn fixed_point(data: &[u8]) -> R<f64> {
        let b: [u8; 8] = data
            .get(..8)
            .ok_or("no fixed point")?
            .try_into()
            .map_err(|_| "no fixed point")?;
        Ok(f64::from_be_bytes(b))
    }

    /// One half-byte-encoded integer, as `decodeInt`.
    fn int(data: &[u8], di: &mut usize, half: &mut bool) -> R<u32> {
        let nibble = |di: &mut usize, half: &mut bool| -> R<u32> {
            let byte = *data.get(*di).ok_or("truncated")?;
            let v = if *half {
                *di += 1;
                byte & 0xf
            } else {
                byte >> 4
            };
            *half = !*half;
            Ok(u32::from(v))
        };
        let head = nibble(di, half)?;
        let (n, mut res) = if head <= 8 {
            (head, 0u32)
        } else {
            let n = head - 8;
            (n, (0..n).fold(0u32, |r, i| r | (0xf000_0000u32 >> (4 * i))))
        };
        if n == 8 {
            return Ok(res);
        }
        for i in n..8 {
            let hb = nibble(di, half)?;
            res |= hb << ((i - n) * 4);
        }
        Ok(res)
    }

    pub fn linear(data: &[u8]) -> R<Vec<f64>> {
        if data.is_empty() {
            return Ok(Vec::new());
        }
        let fp = fixed_point(data)?;
        if data.len() == 8 {
            return Ok(Vec::new());
        }
        let word = |at: usize| -> R<i64> {
            let b: [u8; 4] = data
                .get(at..at + 4)
                .ok_or("truncated")?
                .try_into()
                .map_err(|_| "truncated")?;
            Ok(i64::from(u32::from_le_bytes(b)))
        };
        let mut ints = [0i64, word(8)?, 0];
        let mut out = vec![ints[1] as f64 / fp];
        if data.len() == 12 {
            return Ok(out);
        }
        ints[2] = word(12)?;
        out.push(ints[2] as f64 / fp);
        let (mut di, mut half) = (16usize, false);
        while di < data.len() {
            if di == data.len() - 1 && half && data[di] & 0xf == 0 {
                break;
            }
            ints[0] = ints[1];
            ints[1] = ints[2];
            let diff = int(data, &mut di, &mut half)? as i32 as i64;
            let y = ints[1]
                .checked_mul(2)
                .and_then(|v| v.checked_sub(ints[0]))
                .and_then(|v| v.checked_add(diff))
                .ok_or("overflow")?;
            out.push(y as f64 / fp);
            ints[2] = y;
        }
        Ok(out)
    }

    pub fn pic(data: &[u8]) -> R<Vec<f64>> {
        let (mut out, mut di, mut half) = (Vec::new(), 0usize, false);
        while di < data.len() {
            if di == data.len() - 1 && half && data[di] & 0xf == 0 {
                break;
            }
            out.push(f64::from(int(data, &mut di, &mut half)?));
        }
        Ok(out)
    }

    pub fn slof(data: &[u8]) -> R<Vec<f64>> {
        if data.is_empty() {
            return Ok(Vec::new());
        }
        let fp = fixed_point(data)?;
        Ok(data[8..]
            .chunks_exact(2)
            .map(|c| (f64::from(u16::from_le_bytes([c[0], c[1]])) / fp).exp() - 1.0)
            .collect())
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn half_byte_integers() {
            // 0x0 head: eight half-bytes follow, least significant first.
            let mut di = 0;
            let mut half = false;
            let data = [0x01, 0x00, 0x00, 0x00, 0x00];
            // head 0, then nibbles 1,0,0,0,0,0,0,0 -> 1
            assert_eq!(super::int(&data, &mut di, &mut half), Ok(1));
            // head 7: one half-byte follows.
            let (mut di, mut half) = (0, false);
            assert_eq!(super::int(&[0x75], &mut di, &mut half), Ok(5));
            // head 8: zero.
            let (mut di, mut half) = (0, false);
            assert_eq!(super::int(&[0x80], &mut di, &mut half), Ok(0));
            // Truncated input is an error, not a panic.
            let (mut di, mut half) = (0, false);
            assert!(super::int(&[0x00], &mut di, &mut half).is_err());
        }
    }
}
