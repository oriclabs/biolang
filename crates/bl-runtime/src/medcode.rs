//! Medical coding core: ICD-10 normalisation, chapters and case definitions,
//! the Charlson and Elixhauser comorbidity indices, and ATC levels.
//!
//! Pure rules, no dictionaries: the code lists are the published ICD-10
//! definitions of Quan et al. (2005, Med Care 43:1130), the weights those of
//! Charlson (1987), Quan (2011) and van Walraven (2009). Every 3- and
//! 4-character code is checked against R's `comorbidity` package in the
//! tests. Codes are matched by prefix on their undotted, upper-case form, so
//! ICD-10-CM's longer codes fall under the WHO categories they extend.

use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::{Arity, RecordMap, Table, Value};

pub fn medcode_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("icd_normalize", Arity::Range(1, 2)),
        ("icd_chapter", Arity::Exact(1)),
        ("icd_match", Arity::Exact(2)),
        ("charlson_index", Arity::Range(1, 2)),
        ("elixhauser_index", Arity::Range(1, 2)),
        ("atc_level", Arity::Exact(2)),
    ]
}

pub fn is_medcode_builtin(name: &str) -> bool {
    matches!(
        name,
        "icd_normalize"
            | "icd_chapter"
            | "icd_match"
            | "charlson_index"
            | "elixhauser_index"
            | "atc_level"
    )
}

pub fn call_medcode_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "icd_normalize" => builtin_icd_normalize(args),
        "icd_chapter" => builtin_icd_chapter(args),
        "icd_match" => builtin_icd_match(args),
        "charlson_index" => builtin_comorbidity_index(args, &CHARLSON),
        "elixhauser_index" => builtin_comorbidity_index(args, &ELIXHAUSER),
        "atc_level" => builtin_atc_level(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown medical coding builtin '{name}'"),
            None,
        )),
    }
}

// ── ICD-10 codes ────────────────────────────────────────────────────────────

/// The undotted, upper-case form of an ICD-10 code, or None when it is not
/// one: a letter, a digit, a letter or digit, then up to four more (the
/// ICD-10-CM extensions, placeholders and seventh characters).
pub fn icd10_clean(code: &str) -> Option<String> {
    let cleaned: String = code
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '.')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let chars: Vec<char> = cleaned.chars().collect();
    let valid = (3..=7).contains(&chars.len())
        && chars[0].is_ascii_uppercase()
        && chars[1].is_ascii_digit()
        && chars[2..].iter().all(|c| c.is_ascii_alphanumeric());
    valid.then_some(cleaned)
}

fn icd10_dotted(cleaned: &str) -> String {
    if cleaned.len() > 3 {
        format!("{}.{}", &cleaned[..3], &cleaned[3..])
    } else {
        cleaned.to_string()
    }
}

/// Applies `f` to a Str, or to each element of a List (nil stays nil), so
/// each coding function takes one code or a column of them.
fn map_codes(value: &Value, func: &str, f: &dyn Fn(&str) -> Result<Value>) -> Result<Value> {
    match value {
        Value::Str(code) => f(code),
        Value::Nil => Ok(Value::Nil),
        Value::List(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items.iter() {
                out.push(match item {
                    Value::Str(code) => f(code)?,
                    Value::Nil => Value::Nil,
                    other => {
                        return Err(BioLangError::type_error(
                            format!("{func}() codes must be Str, got {}", other.type_of()),
                            None,
                        ))
                    }
                });
            }
            Ok(Value::List(out.into()))
        }
        other => Err(BioLangError::type_error(
            format!(
                "{func}() takes a code (Str) or a List of codes, got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

/// icd_normalize(code, {dot: true}) — "e119 " becomes "E11.9"; {dot: false}
/// gives "E119". Not an ICD-10 code: nil, so bad codes can be counted.
fn builtin_icd_normalize(args: Vec<Value>) -> Result<Value> {
    let dot = match args.get(1) {
        None => true,
        Some(Value::Record(options)) => {
            for key in options.keys() {
                if key != "dot" {
                    return Err(BioLangError::type_error(
                        format!("icd_normalize() unknown option '{key}' (expected: dot)"),
                        None,
                    ));
                }
            }
            match options.get("dot") {
                None => true,
                Some(Value::Bool(b)) => *b,
                Some(other) => {
                    return Err(BioLangError::type_error(
                        format!("icd_normalize() dot must be Bool, got {}", other.type_of()),
                        None,
                    ))
                }
            }
        }
        Some(other) => {
            return Err(BioLangError::type_error(
                format!(
                    "icd_normalize() options must be Record, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    map_codes(&args[0], "icd_normalize", &|code| {
        Ok(match icd10_clean(code) {
            Some(cleaned) if dot => Value::Str(icd10_dotted(&cleaned)),
            Some(cleaned) => Value::Str(cleaned),
            None => Value::Nil,
        })
    })
}

/// ICD-10 chapters by category range. The ranges take in both WHO ICD-10
/// and ICD-10-CM (C00-D49 for neoplasms, O9A in pregnancy, V00-Y99).
const CHAPTERS: &[(&str, &str, &str)] = &[
    ("A00", "B99", "Certain infectious and parasitic diseases"),
    ("C00", "D49", "Neoplasms"),
    (
        "D50",
        "D89",
        "Diseases of the blood and blood-forming organs and certain disorders involving the immune mechanism",
    ),
    ("E00", "E90", "Endocrine, nutritional and metabolic diseases"),
    ("F00", "F99", "Mental and behavioural disorders"),
    ("G00", "G99", "Diseases of the nervous system"),
    ("H00", "H59", "Diseases of the eye and adnexa"),
    ("H60", "H95", "Diseases of the ear and mastoid process"),
    ("I00", "I99", "Diseases of the circulatory system"),
    ("J00", "J99", "Diseases of the respiratory system"),
    ("K00", "K95", "Diseases of the digestive system"),
    ("L00", "L99", "Diseases of the skin and subcutaneous tissue"),
    ("M00", "M99", "Diseases of the musculoskeletal system and connective tissue"),
    ("N00", "N99", "Diseases of the genitourinary system"),
    ("O00", "O9Z", "Pregnancy, childbirth and the puerperium"),
    ("P00", "P96", "Certain conditions originating in the perinatal period"),
    (
        "Q00",
        "Q99",
        "Congenital malformations, deformations and chromosomal abnormalities",
    ),
    (
        "R00",
        "R99",
        "Symptoms, signs and abnormal clinical and laboratory findings, not elsewhere classified",
    ),
    (
        "S00",
        "T98",
        "Injury, poisoning and certain other consequences of external causes",
    ),
    ("V00", "Y99", "External causes of morbidity and mortality"),
    (
        "Z00",
        "Z99",
        "Factors influencing health status and contact with health services",
    ),
    ("U00", "U99", "Codes for special purposes"),
];

const ROMAN: &[&str] = &[
    "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X", "XI", "XII", "XIII", "XIV", "XV",
    "XVI", "XVII", "XVIII", "XIX", "XX", "XXI", "XXII",
];

/// icd_chapter(code) — {chapter, roman, title, range}, or nil for a code
/// that is not ICD-10 or falls in no chapter.
fn builtin_icd_chapter(args: Vec<Value>) -> Result<Value> {
    map_codes(&args[0], "icd_chapter", &|code| {
        let Some(cleaned) = icd10_clean(code) else {
            return Ok(Value::Nil);
        };
        let category = &cleaned[..3];
        for (i, (start, end, title)) in CHAPTERS.iter().enumerate() {
            if *start <= category && category <= *end {
                let mut record = RecordMap::new();
                record.insert("chapter".into(), Value::Int(i as i64 + 1));
                record.insert("roman".into(), Value::Str(ROMAN[i].into()));
                record.insert("title".into(), Value::Str((*title).into()));
                let end = if *end == "O9Z" { "O9A" } else { end };
                record.insert("range".into(), Value::Str(format!("{start}-{end}")));
                return Ok(Value::Record(record.into()));
            }
        }
        Ok(Value::Nil)
    })
}

/// Does an undotted code fall under a pattern? "E11" is a prefix; "I20-I25"
/// a range compared on the bounds' length ("E110-E115" covers E11.0-E11.5
/// and everything under them). A trailing "*" is the same as a prefix.
fn code_matches(code: &str, pattern: &str) -> bool {
    match pattern.split_once('-') {
        Some((low, high)) => {
            let width = low.len();
            code.len() >= width && low <= &code[..width] && &code[..width] <= high
        }
        None => code.starts_with(pattern),
    }
}

/// Patterns cleaned the same way as codes, checked once.
fn clean_patterns(value: &Value, func: &str) -> Result<Vec<String>> {
    let raw: Vec<&Value> = match value {
        Value::List(items) => items.iter().collect(),
        single => vec![single],
    };
    let mut patterns = Vec::with_capacity(raw.len());
    for item in raw {
        let Value::Str(text) = item else {
            return Err(BioLangError::type_error(
                format!(
                    "{func}() patterns must be Str or List of Str, got {}",
                    item.type_of()
                ),
                None,
            ));
        };
        let clean = |part: &str| -> Result<String> {
            let part: String = part
                .chars()
                .filter(|c| !c.is_whitespace() && *c != '.' && *c != '*')
                .map(|c| c.to_ascii_uppercase())
                .collect();
            let ok = !part.is_empty()
                && part.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                && part.chars().all(|c| c.is_ascii_alphanumeric());
            if ok {
                Ok(part)
            } else {
                Err(BioLangError::type_error(
                    format!("{func}() '{text}' is not an ICD-10 code, prefix or range"),
                    None,
                ))
            }
        };
        let pattern = match text.split_once('-') {
            Some((low, high)) => {
                let (low, high) = (clean(low)?, clean(high)?);
                if low.len() != high.len() || low > high {
                    return Err(BioLangError::type_error(
                        format!(
                            "{func}() range '{text}' needs two bounds of the same length, low first"
                        ),
                        None,
                    ));
                }
                format!("{low}-{high}")
            }
            None => clean(text)?,
        };
        patterns.push(pattern);
    }
    Ok(patterns)
}

/// icd_match(code, patterns) — true when the code falls under any of the
/// prefixes ("E11") or ranges ("I20-I25") of a case definition. A List of
/// codes gives a List of Bool; an invalid code or nil gives false.
fn builtin_icd_match(args: Vec<Value>) -> Result<Value> {
    let patterns = clean_patterns(&args[1], "icd_match")?;
    let result = map_codes(&args[0], "icd_match", &|code| {
        Ok(Value::Bool(icd10_clean(code).is_some_and(|cleaned| {
            patterns.iter().any(|p| code_matches(&cleaned, p))
        })))
    })?;
    // nil codes in a column are not a match.
    Ok(match result {
        Value::Nil => Value::Bool(false),
        Value::List(items) => Value::List(
            items
                .iter()
                .map(|v| {
                    if matches!(v, Value::Nil) {
                        Value::Bool(false)
                    } else {
                        v.clone()
                    }
                })
                .collect::<Vec<_>>()
                .into(),
        ),
        other => other,
    })
}

// ── Comorbidity indices ─────────────────────────────────────────────────────

struct Condition {
    name: &'static str,
    patterns: &'static [&'static str],
}

struct Index {
    func: &'static str,
    conditions: &'static [Condition],
    /// Named weight sets, the first the default; one weight per condition.
    weights: &'static [(&'static str, &'static [i64])],
    /// (milder, more severe): when both are present only the severe counts.
    hierarchy: &'static [(&'static str, &'static str)],
}

const CHF: &[&str] = &[
    "I099",
    "I110",
    "I130",
    "I132",
    "I255",
    "I420",
    "I425-I429",
    "I43",
    "I50",
    "P290",
];
const PVD: &[&str] = &[
    "I70", "I71", "I731", "I738", "I739", "I771", "I790", "I792", "K551", "K558", "K559", "Z958",
    "Z959",
];
const CPD: &[&str] = &["I278", "I279", "J40-J47", "J60-J67", "J684", "J701", "J703"];
const PARALYSIS: &[&str] = &[
    "G041",
    "G114",
    "G801",
    "G802",
    "G81",
    "G82",
    "G830-G834",
    "G839",
];
const AIDS: &[&str] = &["B20-B22", "B24"];
const METASTATIC: &[&str] = &["C77-C80"];

const CHARLSON: Index = Index {
    func: "charlson_index",
    conditions: &[
        Condition {
            name: "mi",
            patterns: &["I21", "I22", "I252"],
        },
        Condition {
            name: "chf",
            patterns: CHF,
        },
        Condition {
            name: "pvd",
            patterns: PVD,
        },
        Condition {
            name: "cevd",
            patterns: &["G45", "G46", "H340", "I60-I69"],
        },
        Condition {
            name: "dementia",
            patterns: &["F00-F03", "F051", "G30", "G311"],
        },
        Condition {
            name: "cpd",
            patterns: CPD,
        },
        Condition {
            name: "rheumd",
            patterns: &["M05", "M06", "M315", "M32-M34", "M351", "M353", "M360"],
        },
        Condition {
            name: "pud",
            patterns: &["K25-K28"],
        },
        Condition {
            name: "mld",
            patterns: &[
                "B18",
                "K700-K703",
                "K709",
                "K713-K715",
                "K717",
                "K73",
                "K74",
                "K760",
                "K762-K764",
                "K768",
                "K769",
                "Z944",
            ],
        },
        Condition {
            name: "diab",
            patterns: &[
                "E100", "E101", "E106", "E108", "E109", "E110", "E111", "E116", "E118", "E119",
                "E120", "E121", "E126", "E128", "E129", "E130", "E131", "E136", "E138", "E139",
                "E140", "E141", "E146", "E148", "E149",
            ],
        },
        Condition {
            name: "diabwc",
            patterns: &[
                "E102-E105",
                "E107",
                "E112-E115",
                "E117",
                "E122-E125",
                "E127",
                "E132-E135",
                "E137",
                "E142-E145",
                "E147",
            ],
        },
        Condition {
            name: "hp",
            patterns: PARALYSIS,
        },
        Condition {
            name: "rend",
            patterns: &[
                "I120",
                "I131",
                "N032-N037",
                "N052-N057",
                "N18",
                "N19",
                "N250",
                "Z490-Z492",
                "Z940",
                "Z992",
            ],
        },
        Condition {
            name: "canc",
            patterns: &[
                "C00-C26", "C30-C34", "C37-C41", "C43", "C45-C58", "C60-C76", "C81-C85", "C88",
                "C90-C97",
            ],
        },
        Condition {
            name: "msld",
            patterns: &[
                "I850", "I859", "I864", "I982", "K704", "K711", "K721", "K729", "K765", "K766",
                "K767",
            ],
        },
        Condition {
            name: "metacanc",
            patterns: METASTATIC,
        },
        Condition {
            name: "aids",
            patterns: AIDS,
        },
    ],
    weights: &[
        (
            "charlson",
            &[1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 2, 2, 2, 2, 3, 6, 6],
        ),
        ("quan", &[0, 2, 0, 0, 2, 1, 1, 0, 2, 0, 1, 2, 1, 2, 4, 6, 4]),
        ("none", &[1; 17]),
    ],
    hierarchy: &[("mld", "msld"), ("diab", "diabwc"), ("canc", "metacanc")],
};

const ELIXHAUSER: Index = Index {
    func: "elixhauser_index",
    conditions: &[
        Condition {
            name: "chf",
            patterns: CHF,
        },
        Condition {
            name: "carit",
            patterns: &[
                "I441-I443",
                "I456",
                "I459",
                "I47-I49",
                "R000",
                "R001",
                "R008",
                "T821",
                "Z450",
                "Z950",
            ],
        },
        Condition {
            name: "valv",
            patterns: &[
                "A520",
                "I05-I08",
                "I091",
                "I098",
                "I34-I39",
                "Q230-Q233",
                "Z952-Z954",
            ],
        },
        Condition {
            name: "pcd",
            patterns: &["I26", "I27", "I280", "I288", "I289"],
        },
        Condition {
            name: "pvd",
            patterns: PVD,
        },
        Condition {
            name: "hypunc",
            patterns: &["I10"],
        },
        Condition {
            name: "hypc",
            patterns: &["I11-I13", "I15"],
        },
        Condition {
            name: "para",
            patterns: PARALYSIS,
        },
        Condition {
            name: "ond",
            patterns: &[
                "G10-G13", "G20-G22", "G254", "G255", "G312", "G318", "G319", "G32", "G35-G37",
                "G40", "G41", "G931", "G934", "R470", "R56",
            ],
        },
        Condition {
            name: "cpd",
            patterns: CPD,
        },
        Condition {
            name: "diabunc",
            patterns: &[
                "E100", "E101", "E109", "E110", "E111", "E119", "E120", "E121", "E129", "E130",
                "E131", "E139", "E140", "E141", "E149",
            ],
        },
        Condition {
            name: "diabc",
            patterns: &[
                "E102-E108",
                "E112-E118",
                "E122-E128",
                "E132-E138",
                "E142-E148",
            ],
        },
        Condition {
            name: "hypothy",
            patterns: &["E00-E03", "E890"],
        },
        Condition {
            name: "rf",
            patterns: &[
                "I120",
                "I131",
                "N18",
                "N19",
                "N250",
                "Z490-Z492",
                "Z940",
                "Z992",
            ],
        },
        Condition {
            name: "ld",
            patterns: &[
                "B18",
                "I85",
                "I864",
                "I982",
                "K70",
                "K711",
                "K713-K715",
                "K717",
                "K72-K74",
                "K760",
                "K762-K769",
                "Z944",
            ],
        },
        Condition {
            name: "pud",
            patterns: &[
                "K257", "K259", "K267", "K269", "K277", "K279", "K287", "K289",
            ],
        },
        Condition {
            name: "aids",
            patterns: AIDS,
        },
        Condition {
            name: "lymph",
            patterns: &["C81-C85", "C88", "C96", "C900", "C902"],
        },
        Condition {
            name: "metacanc",
            patterns: METASTATIC,
        },
        Condition {
            name: "solidtum",
            patterns: &[
                "C00-C26", "C30-C34", "C37-C41", "C43", "C45-C58", "C60-C76", "C97",
            ],
        },
        Condition {
            name: "rheumd",
            patterns: &[
                "L940",
                "L941",
                "L943",
                "M05",
                "M06",
                "M08",
                "M120",
                "M123",
                "M30",
                "M310-M313",
                "M32-M35",
                "M45",
                "M461",
                "M468",
                "M469",
            ],
        },
        Condition {
            name: "coag",
            patterns: &["D65-D68", "D691", "D693-D696"],
        },
        Condition {
            name: "obes",
            patterns: &["E66"],
        },
        Condition {
            name: "wloss",
            patterns: &["E40-E46", "R634", "R64"],
        },
        Condition {
            name: "fed",
            patterns: &["E222", "E86", "E87"],
        },
        Condition {
            name: "blane",
            patterns: &["D500"],
        },
        Condition {
            name: "dane",
            patterns: &["D508", "D509", "D51-D53"],
        },
        Condition {
            name: "alcohol",
            patterns: &[
                "F10", "E52", "G621", "I426", "K292", "K700", "K703", "K709", "T51", "Z502",
                "Z714", "Z721",
            ],
        },
        Condition {
            name: "drug",
            patterns: &["F11-F16", "F18", "F19", "Z715", "Z722"],
        },
        Condition {
            name: "psycho",
            patterns: &["F20", "F22-F25", "F28", "F29", "F302", "F312", "F315"],
        },
        Condition {
            name: "depre",
            patterns: &["F204", "F313-F315", "F32", "F33", "F341", "F412", "F432"],
        },
    ],
    weights: &[
        (
            "vw",
            &[
                7, 5, -1, 4, 2, 0, 0, 7, 6, 3, 0, 0, 0, 5, 11, 0, 0, 9, 12, 4, 0, 3, -4, 6, 5, -2,
                -2, 0, -7, 0, -3,
            ],
        ),
        ("none", &[1; 31]),
    ],
    hierarchy: &[
        ("hypunc", "hypc"),
        ("diabunc", "diabc"),
        ("solidtum", "metacanc"),
    ],
};

/// Which conditions one code falls under.
fn flag_code(index: &Index, code: &str, flags: &mut [bool]) {
    if let Some(cleaned) = icd10_clean(code) {
        for (flag, condition) in flags.iter_mut().zip(index.conditions) {
            if !*flag && condition.patterns.iter().any(|p| code_matches(&cleaned, p)) {
                *flag = true;
            }
        }
    }
}

fn apply_hierarchy(index: &Index, flags: &mut [bool]) {
    let position = |name: &str| index.conditions.iter().position(|c| c.name == name);
    for (milder, severe) in index.hierarchy {
        if let (Some(m), Some(s)) = (position(milder), position(severe)) {
            if flags[s] {
                flags[m] = false;
            }
        }
    }
}

fn score(weights: &[i64], flags: &[bool]) -> i64 {
    weights
        .iter()
        .zip(flags)
        .filter(|(_, f)| **f)
        .map(|(w, _)| *w)
        .sum()
}

/// charlson_index / elixhauser_index.
///
/// One patient's codes (a List) give {score, conditions, <flag>...}. A long
/// table of codes, one row per diagnosis, gives one row per patient: the id,
/// a 0/1 column per condition, and the score. Options: id and code (the
/// table's columns, default "id" and "code"), weights ("charlson" or "quan"
/// for Charlson, "vw" for Elixhauser, "none" to count conditions) and
/// hierarchy (default true: a milder form is dropped when the severe form is
/// present, as R's comorbidity with assign0 = TRUE).
fn builtin_comorbidity_index(args: Vec<Value>, index: &Index) -> Result<Value> {
    let func = index.func;
    let empty = RecordMap::new();
    let options = match args.get(1) {
        None => &empty,
        Some(Value::Record(options)) => options.as_ref(),
        Some(other) => {
            return Err(BioLangError::type_error(
                format!("{func}() options must be Record, got {}", other.type_of()),
                None,
            ))
        }
    };
    for key in options.keys() {
        if !matches!(key.as_str(), "id" | "code" | "weights" | "hierarchy") {
            return Err(BioLangError::type_error(
                format!("{func}() unknown option '{key}' (expected: id, code, weights, hierarchy)"),
                None,
            ));
        }
    }
    let text_option = |key: &str| -> Result<Option<&str>> {
        match options.get(key) {
            None => Ok(None),
            Some(Value::Str(s)) => Ok(Some(s.as_str())),
            Some(other) => Err(BioLangError::type_error(
                format!("{func}() {key} must be Str, got {}", other.type_of()),
                None,
            )),
        }
    };
    let weights_name = text_option("weights")?.unwrap_or(index.weights[0].0);
    let Some((_, weights)) = index.weights.iter().find(|(name, _)| *name == weights_name) else {
        let names: Vec<&str> = index.weights.iter().map(|(n, _)| *n).collect();
        return Err(BioLangError::type_error(
            format!("{func}() weights must be one of: {}", names.join(", ")),
            None,
        ));
    };
    let hierarchy = match options.get("hierarchy") {
        None => true,
        Some(Value::Bool(b)) => *b,
        Some(other) => {
            return Err(BioLangError::type_error(
                format!("{func}() hierarchy must be Bool, got {}", other.type_of()),
                None,
            ))
        }
    };
    let n = index.conditions.len();
    let finish = |flags: &mut Vec<bool>| {
        if hierarchy {
            apply_hierarchy(index, flags);
        }
        score(weights, flags)
    };

    match &args[0] {
        Value::List(codes) => {
            let mut flags = vec![false; n];
            for code in codes.iter() {
                match code {
                    Value::Str(code) => flag_code(index, code, &mut flags),
                    Value::Nil => {}
                    other => {
                        return Err(BioLangError::type_error(
                            format!("{func}() codes must be Str, got {}", other.type_of()),
                            None,
                        ))
                    }
                }
            }
            let total = finish(&mut flags);
            let mut record = RecordMap::new();
            record.insert("score".into(), Value::Int(total));
            let present: Vec<Value> = index
                .conditions
                .iter()
                .zip(&flags)
                .filter(|(_, f)| **f)
                .map(|(c, _)| Value::Str(c.name.into()))
                .collect();
            record.insert("conditions".into(), Value::List(present.into()));
            for (condition, flag) in index.conditions.iter().zip(&flags) {
                record.insert(condition.name.into(), Value::Bool(*flag));
            }
            Ok(Value::Record(record.into()))
        }
        Value::Table(table) => {
            let id_name = text_option("id")?.unwrap_or("id");
            let code_name = text_option("code")?.unwrap_or("code");
            let column = |name: &str| {
                table.col_index(name).ok_or_else(|| {
                    BioLangError::type_error(
                        format!(
                            "{func}() table has no '{name}' column (set the id and code options)"
                        ),
                        None,
                    )
                })
            };
            let (id_col, code_col) = (column(id_name)?, column(code_name)?);
            // Patients in the order they first appear.
            let mut order: Vec<Value> = Vec::new();
            let mut position: std::collections::HashMap<String, usize> = Default::default();
            let mut patients: Vec<Vec<bool>> = Vec::new();
            for row in table.rows.iter() {
                let id = row.get(id_col).cloned().unwrap_or(Value::Nil);
                let key = format!("{}:{id}", id.type_of());
                let slot = *position.entry(key).or_insert_with(|| {
                    order.push(id.clone());
                    patients.push(vec![false; n]);
                    patients.len() - 1
                });
                match row.get(code_col) {
                    Some(Value::Str(code)) => flag_code(index, code, &mut patients[slot]),
                    Some(Value::Nil) | None => {}
                    Some(other) => {
                        return Err(BioLangError::type_error(
                            format!("{func}() codes must be Str, got {}", other.type_of()),
                            None,
                        ))
                    }
                }
            }
            let mut columns = vec![id_name.to_string()];
            columns.extend(index.conditions.iter().map(|c| c.name.to_string()));
            columns.push("score".into());
            let rows = order
                .into_iter()
                .zip(patients)
                .map(|(id, mut flags)| {
                    let total = finish(&mut flags);
                    let mut row = vec![id];
                    row.extend(flags.iter().map(|f| Value::Int(*f as i64)));
                    row.push(Value::Int(total));
                    row
                })
                .collect();
            Ok(Value::Table(Table::new(columns, rows)))
        }
        other => Err(BioLangError::type_error(
            format!(
                "{func}() takes one patient's codes (List) or a table with id and code columns, got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

// ── ATC ─────────────────────────────────────────────────────────────────────

/// atc_level(code, level) — the code truncated to an ATC level: 1 anatomical
/// group ("N"), 2 therapeutic ("N02"), 3 pharmacological ("N02B"), 4 chemical
/// ("N02BE"), 5 substance ("N02BE01"). nil when the code is not ATC or is
/// too short for that level.
fn builtin_atc_level(args: Vec<Value>) -> Result<Value> {
    let level = match &args[1] {
        Value::Int(l) if (1..=5).contains(l) => *l as usize,
        other => {
            return Err(BioLangError::type_error(
                format!("atc_level() level must be 1 to 5, got {other}"),
                None,
            ))
        }
    };
    let width = [1, 3, 4, 5, 7][level - 1];
    map_codes(&args[0], "atc_level", &|code| {
        let cleaned: String = code
            .chars()
            .filter(|c| !c.is_whitespace())
            .map(|c| c.to_ascii_uppercase())
            .collect();
        let chars: Vec<char> = cleaned.chars().collect();
        // Letter, two digits, letter, letter, two digits.
        let shape = |i: usize, c: &char| match i {
            0 | 3 | 4 => c.is_ascii_uppercase(),
            1 | 2 | 5 | 6 => c.is_ascii_digit(),
            _ => false,
        };
        let valid = matches!(chars.len(), 1 | 3 | 4 | 5 | 7)
            && chars.iter().enumerate().all(|(i, c)| shape(i, c));
        Ok(if valid && chars.len() >= width {
            Value::Str(cleaned[..width].to_string())
        } else {
            Value::Nil
        })
    })
}
