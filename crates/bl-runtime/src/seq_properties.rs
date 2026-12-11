//! `protein_properties`, and `tm` when it is given options. The science is in
//! `bio_core::protein_props` and `bio_core::melting`.

use bl_core::bio_core::melting::{
    gc_formula, nearest_neighbour, wallace, Duplex, Salt, SaltCorrection, Strands, GC_FORMULAS,
    NEAREST_NEIGHBOURS, SALT_CORRECTIONS,
};
use bl_core::bio_core::protein_props::Protein;
use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::{Arity, RecordMap, Value};

use crate::text_files::{bool_option, list, options_arg, record, str_option, type_error};

pub fn seq_properties_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![("protein_properties", Arity::Range(1, 2))]
}

pub fn is_seq_properties_builtin(name: &str) -> bool {
    name == "protein_properties"
}

pub fn call_seq_properties_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "protein_properties" => builtin_protein_properties(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown sequence property builtin '{name}'"),
            None,
        )),
    }
}

/// A number from the options.
fn number_option(opts: &RecordMap, key: &str, func: &str) -> Result<Option<f64>> {
    match opts.get(key) {
        None | Some(Value::Nil) => Ok(None),
        Some(Value::Int(n)) => Ok(Some(*n as f64)),
        Some(Value::Float(x)) if x.is_finite() => Ok(Some(*x)),
        Some(other) => Err(type_error(
            func,
            format!("{key} must be a number, got {other}"),
        )),
    }
}

/// protein_properties(seq, {ph, flexibility}) — what ProtParam reports.
fn builtin_protein_properties(args: Vec<Value>) -> Result<Value> {
    let func = "protein_properties";
    let sequence = match &args[0] {
        Value::Protein(s) => &s.data,
        Value::Str(s) => s,
        other => {
            return Err(type_error(
                func,
                format!("needs a Protein or Str, got {}", other.type_of()),
            ))
        }
    };
    let opts = options_arg(&args, 1, func, &["ph", "flexibility"])?;
    let ph = number_option(&opts, "ph", func)?.unwrap_or(7.0);
    let flexibility = bool_option(&opts, "flexibility", func)?.unwrap_or(false);
    let protein = Protein::new(sequence).map_err(|reason| type_error(func, reason))?;
    let (reduced, paired) = protein.extinction();
    let (helix, turn, sheet) = protein.structure_fractions();
    let mut fields = vec![
        ("length", Value::Int(protein.len() as i64)),
        ("molecular_weight", Value::Float(protein.molecular_weight())),
        (
            "isoelectric_point",
            Value::Float(protein.isoelectric_point()),
        ),
        ("charge", Value::Float(protein.charge_at(ph))),
        ("gravy", Value::Float(protein.gravy())),
        ("aromaticity", Value::Float(protein.aromaticity())),
        (
            "instability_index",
            Value::Float(protein.instability_index()),
        ),
        ("extinction_reduced", Value::Int(reduced)),
        ("extinction_cystines", Value::Int(paired)),
        ("helix", Value::Float(helix)),
        ("turn", Value::Float(turn)),
        ("sheet", Value::Float(sheet)),
    ];
    if flexibility {
        let values = protein.flexibility().into_iter().map(Value::Float);
        fields.push(("flexibility", list(values)));
    }
    Ok(record(fields))
}

/// The letters of a strand.
fn strand<'a>(value: &'a Value, what: &str) -> Result<&'a str> {
    match value {
        Value::DNA(s) | Value::RNA(s) => Ok(&s.data),
        Value::Str(s) => Ok(s),
        other => Err(type_error(
            "tm",
            format!("{what} must be DNA, RNA or Str, got {}", other.type_of()),
        )),
    }
}

const TM_OPTIONS: [&str; 14] = [
    "method",
    "table",
    "complement",
    "shift",
    "conc",
    "template_conc",
    "self_complementary",
    "na",
    "k",
    "tris",
    "mg",
    "dntps",
    "salt_correction",
    "formula",
];

/// tm(seq, {method, ...}) — the melting temperature by a named method.
pub(crate) fn tm_with_options(args: &[Value]) -> Result<Value> {
    let func = "tm";
    let opts = options_arg(args, 1, func, &TM_OPTIONS)?;
    let sequence = strand(&args[0], "the sequence")?;
    let method = str_option(&opts, "method", func)?.unwrap_or("nn");
    crate::options::one_of(func, "method", method, &["nn", "gc", "wallace"])?;
    let wrong = |option: &str, known: bool| -> Result<()> {
        if known && opts.contains_key(option) {
            return Err(type_error(
                func,
                format!("the option {option} is not one of the method \"{method}\""),
            ));
        }
        Ok(())
    };
    let only_nn = method != "nn";
    wrong("table", only_nn)?;
    wrong("shift", only_nn)?;
    wrong("conc", only_nn)?;
    wrong("template_conc", only_nn)?;
    wrong("self_complementary", only_nn)?;
    wrong("salt_correction", only_nn)?;
    wrong("formula", method != "gc")?;
    let no_wallace = method == "wallace";
    wrong("complement", no_wallace)?;
    wrong("na", no_wallace)?;
    wrong("k", no_wallace)?;
    wrong("tris", no_wallace)?;
    wrong("mg", no_wallace)?;
    wrong("dntps", no_wallace)?;

    let amount = |value: Option<f64>, key: &str, default: f64| -> Result<f64> {
        match value {
            Some(x) if x < 0.0 => Err(type_error(func, format!("{key} cannot be below 0"))),
            value => Ok(value.unwrap_or(default)),
        }
    };
    let complement = match opts.get("complement") {
        None | Some(Value::Nil) => None,
        Some(value) => Some(strand(value, "complement")?),
    };
    let salt = Salt {
        na: amount(number_option(&opts, "na", func)?, "na", 50.0)?,
        k: amount(number_option(&opts, "k", func)?, "k", 0.0)?,
        tris: amount(number_option(&opts, "tris", func)?, "tris", 0.0)?,
        mg: amount(number_option(&opts, "mg", func)?, "mg", 0.0)?,
        dntps: amount(number_option(&opts, "dntps", func)?, "dntps", 0.0)?,
    };
    let celsius = match method {
        "wallace" => wallace(sequence),
        "gc" => {
            let number = match opts.get("formula") {
                None | Some(Value::Nil) => 7,
                Some(Value::Int(n)) if (1..=8).contains(n) => *n as usize,
                Some(other) => {
                    return Err(type_error(
                        func,
                        format!("formula must be a number from 1 to 8, got {other}"),
                    ))
                }
            };
            gc_formula(sequence, complement, &GC_FORMULAS[number - 1], &salt)
        }
        _ => {
            let is_rna = match &args[0] {
                Value::DNA(_) => false,
                Value::RNA(_) => true,
                _ => sequence.contains(['U', 'u']),
            };
            let name = match str_option(&opts, "table", func)? {
                Some(name) => name,
                None if is_rna => "xia_1998",
                None => "allawi_1997",
            };
            let names = NEAREST_NEIGHBOURS.each_ref().map(|t| t.name);
            crate::options::one_of(func, "table", name, &names)?;
            let table = NEAREST_NEIGHBOURS.iter().find(|t| t.name == name);
            let table = table.unwrap_or(&NEAREST_NEIGHBOURS[2]);
            let mismatch = match (&args[0], table.duplex) {
                (Value::DNA(_), Duplex::Rna) => Some("RNA, and the sequence is DNA"),
                (Value::DNA(_), Duplex::Hybrid) => {
                    Some("RNA paired with DNA, and the sequence must be the RNA")
                }
                (Value::RNA(_), Duplex::Dna) => Some("DNA, and the sequence is RNA"),
                _ => None,
            };
            if let Some(reason) = mismatch {
                return Err(type_error(
                    func,
                    format!("the table {name} is for {reason}"),
                ));
            }
            let correction = str_option(&opts, "salt_correction", func)?;
            let correction = correction.unwrap_or("santalucia_1998");
            let names = SALT_CORRECTIONS.map(|(name, _)| name);
            crate::options::one_of(func, "salt_correction", correction, &names)?;
            let correction = SALT_CORRECTIONS
                .iter()
                .find(|(name, _)| *name == correction)
                .map_or(SaltCorrection::SantaLucia1998, |(_, c)| *c);
            let shift = match opts.get("shift") {
                None | Some(Value::Nil) => 0,
                Some(Value::Int(n)) => *n,
                Some(other) => {
                    return Err(type_error(
                        func,
                        format!("shift must be Int, got {}", other.type_of()),
                    ))
                }
            };
            let more = amount(number_option(&opts, "conc", func)?, "conc", 25.0)?;
            let fewer = number_option(&opts, "template_conc", func)?;
            let fewer = amount(fewer, "template_conc", 25.0)?;
            let strands = Strands {
                sequence,
                complement,
                shift,
                concentrations: (more, fewer),
                self_complementary: bool_option(&opts, "self_complementary", func)?
                    .unwrap_or(false),
            };
            nearest_neighbour(&strands, table, &salt, correction)
        }
    };
    celsius
        .map(Value::Float)
        .map_err(|reason| type_error(func, reason))
}
