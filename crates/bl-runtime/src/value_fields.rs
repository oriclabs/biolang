//! An engine value as a record of its fields: `to_record(v)`.
//!
//! A Variant, an AlignedRead, an Interval or a Gene answers `v.chrom` in a
//! script, but a host that receives one (Python, the C interface) had only its
//! type name. `to_record` gives the fields a script can read as a plain
//! record, which every host already knows how to take apart, and a script can
//! use it to spread, print or tabulate one. The names and values are the
//! ones field access gives; a test holds the two together.

use bl_core::error::{BioLangError, Result};
use bl_core::value::{RecordMap, Value};

/// A CIGAR as a list of `{op, len}` records.
pub fn cigar_ops(read: &bl_core::bio_core::AlignedRead) -> Value {
    Value::List(
        read.cigar_ops()
            .into_iter()
            .map(|(op, len)| {
                let mut r = RecordMap::with_capacity(2);
                r.insert("op".into(), Value::Str(op.to_string()));
                r.insert("len".into(), Value::Int(len));
                Value::Record(r.into())
            })
            .collect::<Vec<_>>()
            .into(),
    )
}

/// A Variant's INFO column as a record, parsed as field access parses it.
pub fn variant_info(info: &RecordMap) -> RecordMap {
    let Some(Value::Str(raw)) = info.get("_raw").filter(|_| info.len() == 1) else {
        return info.clone();
    };
    let mut map = RecordMap::new();
    if raw == "." || raw.is_empty() {
        return map;
    }
    let scalar = |v: &str| {
        if v == "." {
            Value::Nil
        } else if let Ok(n) = v.parse::<i64>() {
            Value::Int(n)
        } else if let Ok(f) = v.parse::<f64>() {
            Value::Float(f)
        } else {
            Value::Str(v.to_string())
        }
    };
    for part in raw.split(';').filter(|p| !p.is_empty()) {
        match part.split_once('=') {
            Some((key, val)) if val.contains(',') => {
                let items: Vec<Value> = val.split(',').map(scalar).collect();
                map.insert(key.to_string(), Value::List(items.into()));
            }
            Some((key, val)) => {
                map.insert(key.to_string(), scalar(val));
            }
            None => {
                map.insert(part.to_string(), Value::Bool(true));
            }
        }
    }
    map
}

fn strs(names: &[String]) -> Value {
    Value::List(
        names
            .iter()
            .map(|s| Value::Str(s.clone()))
            .collect::<Vec<_>>()
            .into(),
    )
}

/// The fields of `value` as a record, or `None` for a value that has none
/// (a number, a string, a function). A record or map is returned as it is.
pub fn to_record(value: &Value) -> Option<RecordMap> {
    use bl_core::bio_core::vcf_ops::{classify_variant, is_transition};
    use bl_core::bio_core::VariantType;
    let mut r = RecordMap::new();
    let mut put = |k: &str, v: Value| {
        r.insert(k.to_string(), v);
    };
    match value {
        Value::Record(map) | Value::Map(map) => return Some((**map).clone()),
        Value::Interval(iv) => {
            put("chrom", Value::Str(iv.chrom.clone()));
            put("start", Value::Int(iv.start));
            put("end", Value::Int(iv.end));
            put("strand", Value::Str(iv.strand.to_string()));
        }
        Value::Gene(g) => {
            put("symbol", Value::Str(g.symbol.clone()));
            put("gene_id", Value::Str(g.gene_id.clone()));
            put("chrom", Value::Str(g.chrom.clone()));
            put("start", Value::Int(g.start));
            put("end", Value::Int(g.end));
            put("strand", Value::Str(g.strand.clone()));
            put("biotype", Value::Str(g.biotype.clone()));
            put("description", Value::Str(g.description.clone()));
        }
        Value::Variant(v) => {
            let first_alt = v.alt_allele.split(',').next().unwrap_or("");
            let kind = classify_variant(&v.ref_allele, first_alt);
            let snp = kind == VariantType::Snp;
            put("chrom", Value::Str(v.chrom.clone()));
            put("pos", Value::Int(v.pos));
            put("id", Value::Str(v.id.clone()));
            put("ref", Value::Str(v.ref_allele.clone()));
            put("alt", Value::Str(v.alt_allele.clone()));
            put("qual", v.quality_value());
            put("filter", Value::Str(v.filter.clone()));
            put("info", Value::Record(variant_info(&v.info).into()));
            put(
                "genotype",
                if v.genotype.is_empty() {
                    Value::Nil
                } else {
                    Value::Str(v.genotype.clone())
                },
            );
            put("is_snp", Value::Bool(snp));
            put("is_indel", Value::Bool(kind == VariantType::Indel));
            put(
                "is_transition",
                Value::Bool(snp && is_transition(&v.ref_allele, first_alt)),
            );
            put(
                "is_transversion",
                Value::Bool(snp && !is_transition(&v.ref_allele, first_alt)),
            );
            put(
                "variant_type",
                Value::Str(
                    match kind {
                        VariantType::Snp => "Snp",
                        VariantType::Indel => "Indel",
                        VariantType::Mnp => "Mnp",
                        VariantType::Other => "Other",
                    }
                    .into(),
                ),
            );
            put("is_multiallelic", Value::Bool(v.alt_allele.contains(',')));
        }
        Value::AlignedRead(read) => {
            let mut record = bl_core::value::aligned_read_record(read);
            record.insert("cigar_ops".into(), cigar_ops(read));
            return Some(record);
        }
        Value::Genome(g) => {
            put("name", Value::Str(g.name.clone()));
            put("species", Value::Str(g.species.clone()));
            put("assembly", Value::Str(g.assembly.clone()));
            let chroms = g
                .chromosomes
                .iter()
                .map(|(n, l)| {
                    let mut c = RecordMap::new();
                    c.insert("name".into(), Value::Str(n.clone()));
                    c.insert("length".into(), Value::Int(*l));
                    Value::Record(c.into())
                })
                .collect::<Vec<_>>();
            put("chromosomes", Value::List(chroms.into()));
        }
        Value::Quality(scores) => {
            put(
                "scores",
                Value::List(
                    scores
                        .iter()
                        .map(|s| Value::Int(i64::from(*s)))
                        .collect::<Vec<_>>()
                        .into(),
                ),
            );
            put("length", Value::Int(scores.len() as i64));
        }
        Value::Matrix(m) => {
            put("nrow", Value::Int(m.nrow as i64));
            put("ncol", Value::Int(m.ncol as i64));
            put("row_names", m.row_names.as_deref().map_or(Value::Nil, strs));
            put("col_names", m.col_names.as_deref().map_or(Value::Nil, strs));
            let rows = (0..m.nrow)
                .map(|i| {
                    Value::List(
                        (0..m.ncol)
                            .map(|j| Value::Float(m.get(i, j)))
                            .collect::<Vec<_>>()
                            .into(),
                    )
                })
                .collect::<Vec<_>>();
            put("rows", Value::List(rows.into()));
        }
        Value::SparseMatrix(sm) => {
            let mut rows = Vec::new();
            let mut cols = Vec::new();
            let mut vals = Vec::new();
            for i in 0..sm.nrow {
                for k in sm.indptr[i]..sm.indptr[i + 1] {
                    rows.push(Value::Int(i as i64));
                    cols.push(Value::Int(sm.indices[k] as i64));
                    vals.push(Value::Float(sm.data[k]));
                }
            }
            put("nrow", Value::Int(sm.nrow as i64));
            put("ncol", Value::Int(sm.ncol as i64));
            put("nnz", Value::Int(vals.len() as i64));
            put("rows", Value::List(rows.into()));
            put("cols", Value::List(cols.into()));
            put("vals", Value::List(vals.into()));
            put(
                "row_names",
                sm.row_names.as_deref().map_or(Value::Nil, strs),
            );
            put(
                "col_names",
                sm.col_names.as_deref().map_or(Value::Nil, strs),
            );
        }
        Value::Kmer(k) => {
            put("sequence", Value::Str(k.decode()));
            put("k", Value::Int(i64::from(k.k)));
        }
        Value::EnumValue(e) => {
            put("enum", Value::Str(e.enum_name.clone()));
            put("variant", Value::Str(e.variant.clone()));
            put("fields", Value::List(e.fields.clone().into()));
        }
        Value::Stream(s) => {
            put("label", Value::Str(s.label.clone()));
            put("exhausted", Value::Bool(s.is_exhausted()));
        }
        _ => return None,
    }
    Some(r)
}

/// `to_record(v)`: the builtin.
pub fn builtin_to_record(args: &[Value]) -> Result<Value> {
    match to_record(&args[0]) {
        Some(record) => Ok(Value::Record(record.into())),
        None => Err(BioLangError::type_error(
            format!(
                "to_record() takes a value with fields (Variant, AlignedRead, Interval, Gene, \
                 Genome, Quality, Matrix, SparseMatrix, Kmer, an enum value, a Stream or a \
                 Record), got {}",
                args[0].type_of()
            ),
            None,
        )),
    }
}
