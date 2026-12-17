//! GenBank and EMBL files against Biopython 1.87 (fixtures/genbank/, with
//! expected.json from make_expected.py). Where BioLang differs on purpose,
//! the test says why at the comparison.

use bl_core::value::Value;
use bl_runtime::genbank::call_genbank_builtin;
use md5::{Digest, Md5};
use serde_json::{json, Map, Value as Json};

fn fixture(name: &str) -> String {
    format!(
        "{}/tests/fixtures/genbank/{name}",
        env!("CARGO_MANIFEST_DIR").replace('\\', "/")
    )
}

fn read(name: &str) -> String {
    std::fs::read_to_string(fixture(name))
        .unwrap()
        .replace('\r', "")
}

fn call(name: &str, args: Vec<Value>) -> Result<Value, String> {
    call_genbank_builtin(name, args).map_err(|e| e.into_info().message)
}

fn parse(text: &str) -> Result<Vec<Value>, String> {
    call("parse_genbank", vec![Value::Str(text.into())]).map(|v| items(&v))
}

fn options(entries: &[(&str, Value)]) -> Value {
    Value::Record(
        entries
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect::<bl_core::value::RecordMap>()
            .into(),
    )
}

fn items(value: &Value) -> Vec<Value> {
    match value {
        Value::List(items) => (**items).clone(),
        other => panic!("expected a List, got {}", other.type_of()),
    }
}

fn field(value: &Value, key: &str) -> Value {
    match value {
        Value::Record(map) => map
            .get(key)
            .unwrap_or_else(|| panic!("no field {key}"))
            .clone(),
        other => panic!("expected a Record, got {}", other.type_of()),
    }
}

/// The value as JSON, with nil as null and sequences as their letters. Long
/// text becomes its length and MD5, as in expected.json.
fn plain(value: &Value) -> Json {
    match value {
        Value::Nil => Json::Null,
        Value::Bool(b) => json!(b),
        Value::Int(n) => json!(n),
        Value::Str(s) => short(s),
        Value::DNA(s) | Value::RNA(s) | Value::Protein(s) => short(&s.data),
        Value::List(items) => items.iter().map(plain).collect(),
        Value::Record(map) => map.iter().map(|(k, v)| (k.clone(), plain(v))).collect(),
        other => panic!("unexpected {}", other.type_of()),
    }
}

fn short(text: &str) -> Json {
    if text.chars().count() <= 100 {
        return json!(text);
    }
    let digest = Md5::digest(text.as_bytes());
    json!(format!(
        "md5:{}:{}",
        text.chars().count(),
        hex::encode(digest)
    ))
}

fn expected(name: &str) -> Vec<Json> {
    let all: Json = serde_json::from_str(&read("expected.json")).unwrap();
    all["files"][name].as_array().unwrap().clone()
}

const FILES: [&str; 7] = [
    "U49845.gb",
    "J02482.gb",
    "NM_000518.gb",
    "NP_000509.gb",
    "locations.gb",
    "awkward.gb",
    "embl_style.embl",
];

/// Null for the ways Biopython says "nothing here".
fn none_if_blank(value: &Json) -> Json {
    match value.as_str() {
        Some("" | "." | ";") => Json::Null,
        _ => value.clone(),
    }
}

fn blank(items: &Json) -> bool {
    items == &json!([""])
}

#[derive(Default)]
struct Tally(usize);

impl Tally {
    fn same(&mut self, got: &Json, want: &Json, what: &str) {
        assert_eq!(got, want, "{what}");
        self.0 += 1;
    }
}

#[test]
fn header_annotations_match_biopython() {
    let mut tally = Tally::default();
    for name in FILES {
        let records = items(&call("read_genbank", vec![Value::Str(fixture(name))]).unwrap());
        let want = expected(name);
        assert_eq!(records.len(), want.len(), "{name}");
        for (record, want) in records.iter().zip(&want) {
            let got = plain(record);
            let at = |key: &str| format!("{name} {} {key}", want["id"]);
            for key in ["id", "name", "description", "length", "seq"] {
                tally.same(&got[key], &want[key], &at(key));
            }
            // "BioProject: PRJNA100, PRJNA200" is two references here and one
            // string in Biopython.
            let links: Vec<String> = want["dbxrefs"]
                .as_array()
                .unwrap()
                .iter()
                .flat_map(|x| {
                    let (database, ids) = x.as_str().unwrap().split_once(':').unwrap();
                    ids.split(", ").map(move |id| format!("{database}:{id}"))
                })
                .collect();
            tally.same(&got["dbxrefs"], &json!(links), &at("dbxrefs"));

            let mut notes: Map<String, Json> = want["annotations"].as_object().unwrap().clone();
            let mut take = |key: &str| notes.remove(key).unwrap_or(Json::Null);
            let version = take("sequence_version");
            tally.same(&got["version"], &version, &at("version"));
            for (ours, theirs) in [
                ("molecule_type", "molecule_type"),
                ("topology", "topology"),
                ("division", "data_file_division"),
                ("source", "source"),
                ("organism", "organism"),
                ("contig", "contig"),
            ] {
                tally.same(&got[ours], &none_if_blank(&take(theirs)), &at(ours));
            }
            for key in ["accessions", "taxonomy", "keywords"] {
                let value = take(key);
                let value = if value.is_null() || blank(&value) {
                    json!([])
                } else {
                    value
                };
                tally.same(&got[key], &value, &at(key));
            }
            // Biopython does not keep an EMBL record's DT lines.
            let date = take("date");
            if !name.ends_with(".embl") {
                tally.same(&got["date"], &date, &at("date"));
            }
            // Blank lines in a comment are kept here and dropped there.
            let comment = match field(record, "comment") {
                Value::Str(s) => {
                    let lines: Vec<&str> = s.lines().filter(|l| !l.trim().is_empty()).collect();
                    short(&lines.join("\n"))
                }
                _ => Json::Null,
            };
            tally.same(&comment, &take("comment"), &at("comment"));
            let blocks = match take("structured_comment") {
                Json::Null => json!({}),
                blocks => blocks,
            };
            tally.same(
                &got["structured_comment"],
                &blocks,
                &at("structured comment"),
            );
            for (ours, theirs) in [
                ("gi", "gi"),
                ("segment", "segment"),
                ("dbsource", "db_source"),
            ] {
                let value = take(theirs);
                tally.same(&got["other"][ours], &value, &at(ours));
            }
            let references = take("references");
            let references = references.as_array().unwrap();
            let ours = got["references"].as_array().unwrap();
            assert_eq!(ours.len(), references.len(), "{}", at("references"));
            for (ours, theirs) in ours.iter().zip(references) {
                let ranges: Vec<Json> = ours["ranges"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|r| json!([r["start"], r["end"]]))
                    .collect();
                tally.same(&json!(ranges), &theirs["ranges"], &at("reference ranges"));
                for key in [
                    "authors",
                    "consortium",
                    "title",
                    "journal",
                    "medline",
                    "pubmed",
                    "remark",
                ] {
                    // An EMBL reference's DOI is kept here, in the remark;
                    // Biopython drops it and the RC line.
                    if key == "remark" && name.ends_with(".embl") {
                        continue;
                    }
                    tally.same(&ours[key], &none_if_blank(&theirs[key]), &at(key));
                }
            }
            assert!(notes.is_empty(), "{name}: not compared: {:?}", notes.keys());
        }
    }
    assert!(tally.0 > 450, "{} values compared", tally.0);
    println!("{} header values compared", tally.0);
}

#[test]
fn features_and_their_sequences_match_biopython() {
    let mut tally = Tally::default();
    for name in FILES {
        let records = items(&call("read_genbank", vec![Value::Str(fixture(name))]).unwrap());
        for (record, want) in records.iter().zip(&expected(name)) {
            let features = items(&field(record, "features"));
            let wanted = want["features"].as_array().unwrap();
            assert_eq!(features.len(), wanted.len(), "{name}");
            for (feature, want) in features.iter().zip(wanted) {
                let got = plain(feature);
                let at = |key: &str| format!("{name} {} {} {key}", got["type"], got["location"]);
                tally.same(&got["type"], &want["type"], &at("type"));
                compare_qualifiers(&mut tally, &got, want, &at);
                let sequence = call("feature_seq", vec![record.clone(), feature.clone()]);
                if want["location"].is_null() && want.get("start").is_none() {
                    // `5.9`, one base somewhere from 5 to 9: Biopython cannot
                    // read it and warns.
                    assert_eq!(got["location"], "5.9");
                    assert_eq!((&got["start"], &got["end"]), (&json!(5), &json!(9)));
                    assert!(sequence.unwrap_err().contains("unknown place"));
                    continue;
                }
                compare_location(&mut tally, &got, want, &at);
                let sequence = sequence.map(|s| plain(&s));
                match &want["seq"] {
                    Json::Object(_) => assert!(sequence.is_err(), "{}", at("seq")),
                    seq => tally.same(&sequence.unwrap(), seq, &at("seq")),
                }
                if want["type"] == "CDS" && name != "NP_000509.gb" {
                    compare_translation(&mut tally, record, feature, want, name);
                }
            }
        }
    }
    assert!(tally.0 > 900, "{} values compared", tally.0);
    println!("{} feature values compared", tally.0);
}

fn compare_qualifiers(tally: &mut Tally, got: &Json, want: &Json, at: &dyn Fn(&str) -> String) {
    let ours = got["qualifiers"].as_object().unwrap();
    let theirs = want["qualifiers"].as_object().unwrap();
    let names: Vec<&String> = ours.keys().collect();
    assert_eq!(names, theirs.keys().collect::<Vec<_>>(), "{}", at("names"));
    for (name, values) in ours {
        // A qualifier without a value is true here and "" in Biopython, where
        // it cannot be told from /product="".
        let values: Vec<Json> = values
            .as_array()
            .unwrap()
            .iter()
            .map(|v| {
                if v == &json!(true) {
                    json!("")
                } else {
                    v.clone()
                }
            })
            .collect();
        tally.same(&json!(values), &theirs[name], &at(name));
    }
}

fn compare_location(tally: &mut Tally, got: &Json, want: &Json, at: &dyn Fn(&str) -> String) {
    tally.same(&got["operator"], &want["operator"], &at("operator"));
    let parts = got["parts"].as_array().unwrap();
    let wanted = want["parts"].as_array().unwrap();
    assert_eq!(parts.len(), wanted.len(), "{}", at("parts"));
    let mut elsewhere = false;
    for (part, want) in parts.iter().zip(wanted) {
        elsewhere |= !want["ref"].is_null();
        tally.same(&part["ref"], &want["ref"], &at("ref"));
        tally.same(&part["start"], &want["start"], &at("start"));
        // Biopython gives proteins no strand, or the forward one.
        if part["strand"] != "." {
            tally.same(&part["strand"], &want["strand"], &at("strand"));
        }
        if want["empty"] == json!(true) {
            // 12^13 keeps both its numbers here.
            assert_eq!(part["start_type"], "between");
            assert_eq!(part["end_type"], "between");
            continue;
        }
        for key in ["end", "start_type", "end_type"] {
            tally.same(&part[key], &want[key], &at(key));
        }
    }
    // Biopython's overall start and end mix positions on other sequences
    // with those on this one.
    if !elsewhere && wanted[0]["empty"] == json!(false) {
        tally.same(&got["start"], &want["start"], &at("start"));
        tally.same(&got["end"], &want["end"], &at("end"));
    }
}

fn compare_translation(
    tally: &mut Tally,
    record: &Value,
    feature: &Value,
    want: &Json,
    name: &str,
) {
    let translate = |opts: &[(&str, Value)]| {
        let args = vec![record.clone(), feature.clone(), options(opts)];
        call("feature_translate", args).map(|p| plain(&p))
    };
    let usual = translate(&[]).unwrap();
    let strict = translate(&[("cds", Value::Bool(true))]);
    // /transl_except makes this one a selenoprotein; Biopython leaves that
    // qualifier to the reader.
    let recoded = name == "awkward.gb";
    match &want["cds"] {
        Json::Object(_) => assert!(strict.is_err() || recoded, "{name}"),
        protein => {
            tally.same(&strict.unwrap(), protein, name);
            tally.same(&usual, protein, name);
        }
    }
    let literal = translate(&[("cds", Value::Bool(false))]).unwrap();
    if !recoded {
        tally.same(&literal, &want["plain"], name);
        // What the file itself says the protein is.
        if let Some(stated) = want["qualifiers"]["translation"].get(0) {
            if name != "embl_style.embl" {
                tally.same(&usual, stated, name);
            }
        }
    }
}

#[test]
fn transl_except_puts_in_the_residue_the_file_names() {
    let record = &parse(&read("awkward.gb")).unwrap()[0];
    let cds = &items(&field(record, "features"))[2];
    let protein = call("feature_translate", vec![record.clone(), cds.clone()]).unwrap();
    // ATG TGA AAA CCT CTA GCA GTC ATT TAA CGT: the second codon is Sec by
    // /transl_except; the stop before the last codon stays visible.
    assert_eq!(plain(&protein), json!("MUKPLAVI*R"));
}

#[test]
fn ambiguous_codons_translate_as_in_biopython() {
    let codes = "ACGTRYSWKMBDHVN";
    let mut codons = String::new();
    for a in codes.chars() {
        for b in codes.chars() {
            codons.extend(codes.chars().flat_map(|c| [a, b, c]));
        }
    }
    let end = codons.len();
    let record = options(&[(
        "seq",
        Value::DNA(bl_core::value::BioSequence { data: codons }),
    )]);
    let want: Json = serde_json::from_str(&read("expected.json")).unwrap();
    for table in [1, 2, 11] {
        let args = vec![
            record.clone(),
            Value::Str(format!("1..{end}")),
            options(&[("table", Value::Int(table))]),
        ];
        let protein = call("feature_translate", args).unwrap();
        assert_eq!(plain(&protein), want["ambiguous"][table.to_string()]);
    }
}

#[test]
fn qualifiers_without_a_value_are_true() {
    let record = &parse(&read("awkward.gb")).unwrap()[0];
    let features = items(&field(record, "features"));
    let gene = field(&features[1], "qualifiers");
    assert_eq!(plain(&field(&gene, "pseudo")), json!([true]));
    assert_eq!(
        plain(&field(&gene, "db_xref")),
        json!(["GeneID:1", "HGNC:HGNC:2"])
    );
    let cds = field(&features[2], "qualifiers");
    assert_eq!(plain(&field(&cds, "product")), json!([""]));
}

#[test]
fn windows_line_endings_gzip_streams_and_text_read_the_same() {
    let dir = tempfile::tempdir().unwrap();
    for name in FILES {
        let text = read(name);
        let whole = plain(&Value::List(parse(&text).unwrap().into()));
        let windows = parse(&text.replace('\n', "\r\n")).unwrap();
        assert_eq!(plain(&Value::List(windows.into())), whole, "{name}");

        let path = dir.path().join(format!("{name}.gz"));
        let file = std::fs::File::create(&path).unwrap();
        let mut gz = flate2::write::GzEncoder::new(file, flate2::Compression::fast());
        std::io::Write::write_all(&mut gz, text.as_bytes()).unwrap();
        gz.finish().unwrap();
        let path = Value::Str(path.to_string_lossy().into_owned());
        let zipped = call("read_genbank", vec![path.clone()]).unwrap();
        assert_eq!(plain(&zipped), whole, "{name}.gz");

        let Value::Stream(stream) = call("genbank", vec![path]).unwrap() else {
            panic!("genbank() is a stream");
        };
        let streamed = stream.try_collect_all().unwrap();
        assert_eq!(plain(&Value::List(streamed.into())), whole, "{name} stream");
    }
}

/// Text is written so that reading it gives the same record back, in either
/// layout. check_written.py asks the same of Biopython.
#[test]
fn what_is_written_reads_back_the_same() {
    for name in FILES {
        for record in parse(&read(name)).unwrap() {
            let mut before = plain(&record);
            let text = call("genbank_text", vec![record.clone()]).unwrap();
            let Value::Str(text) = text else { panic!() };
            let again = parse(&text).unwrap_or_else(|e| panic!("{name}: {e}\n{text}"));
            assert_eq!(again.len(), 1);
            let mut after = plain(&again[0]);
            for side in [&mut before, &mut after] {
                let side = side.as_object_mut().unwrap();
                // GenBank has no line for an EMBL record's DT, OG and DR
                // extras, and NCBI no longer writes the GI number.
                side.remove("other");
                if name.ends_with(".embl") {
                    // `genomic DNA` is `DNA` on a LOCUS line; EMBL codes have
                    // GenBank equivalents; SOURCE repeats the organism.
                    side.remove("molecule_type");
                    side.remove("division");
                    side.remove("source");
                    side["description"] =
                        json!(side["description"].as_str().unwrap().trim_end_matches('.'));
                }
            }
            for (key, value) in before.as_object().unwrap() {
                // A record without a division or an accession is given them.
                if value.is_null() || value == &json!([]) {
                    continue;
                }
                assert_eq!(&after[key], value, "{name} {key}");
            }
            let embl = options(&[("format", Value::Str("embl".into()))]);
            let Value::Str(text) = call("genbank_text", vec![record.clone(), embl]).unwrap() else {
                panic!()
            };
            assert!(text.starts_with("ID   "));
            let again = plain(&parse(&text).unwrap_or_else(|e| panic!("{name}: {e}\n{text}"))[0]);
            for key in ["id", "seq", "length", "features", "accessions", "keywords"] {
                assert_eq!(again[key], before[key], "{name} as EMBL: {key}");
            }
        }
    }
}

#[test]
fn files_are_written_compressed_and_named_by_their_extension() {
    let dir = tempfile::tempdir().unwrap();
    let records = Value::List(parse(&read("awkward.gb")).unwrap().into());
    for (name, first) in [
        ("a.gb", "LOCUS"),
        ("a.gb.gz", "LOCUS"),
        ("a.embl", "ID   "),
        ("a.embl.gz", "ID   "),
    ] {
        let path = dir.path().join(name).to_string_lossy().into_owned();
        let count = call(
            "write_genbank",
            vec![records.clone(), Value::Str(path.clone())],
        );
        assert_eq!(plain(&count.unwrap()), json!(3));
        let bytes = std::fs::read(&path).unwrap();
        if name.ends_with(".gz") {
            assert_eq!(&bytes[..2], [0x1f, 0x8b]);
        } else {
            assert!(bytes.starts_with(first.as_bytes()), "{name}");
        }
        let back = items(&call("read_genbank", vec![Value::Str(path)]).unwrap());
        assert_eq!(back.len(), 3);
    }
}

#[test]
fn a_record_made_by_hand_can_be_written() {
    let mut feature = vec![
        ("type", Value::Str("CDS".into())),
        ("start", Value::Int(4)),
        ("end", Value::Int(9)),
        ("strand", Value::Str("-".into())),
        (
            "qualifiers",
            options(&[
                ("gene", Value::Str("a \"b\"".into())),
                ("pseudo", Value::Bool(true)),
                ("codon_start", Value::Int(1)),
            ]),
        ),
    ];
    let make = |feature: &[(&str, Value)], length: usize| {
        let seq = "ACGTACGTACGT"[..length].to_string();
        options(&[
            ("id", Value::Str("MINE.2".into())),
            ("seq", Value::DNA(bl_core::value::BioSequence { data: seq })),
            ("features", Value::List(vec![options(feature)].into())),
        ])
    };
    let Value::Str(text) = call("genbank_text", vec![make(&feature, 12)]).unwrap() else {
        panic!()
    };
    assert!(text.contains("VERSION     MINE.2\n"), "{text}");
    // Full width even with no date: Biopython and others go by the column.
    assert_eq!(text.lines().next().unwrap().len(), 79, "{text}");
    assert!(
        text.contains("     CDS             complement(4..9)\n"),
        "{text}"
    );
    assert!(text.contains("/gene=\"a \"\"b\"\"\"\n"), "{text}");
    assert!(text.contains("/pseudo\n"), "{text}");
    assert!(text.contains("/codon_start=1\n"), "{text}");
    assert_eq!(
        plain(&field(&parse(&text).unwrap()[0], "id")),
        json!("MINE.2")
    );

    let outside = call("genbank_text", vec![make(&feature, 8)]).unwrap_err();
    assert!(outside.contains("outside the sequence"), "{outside}");
    // Moving `end` but not `location` is caught rather than ignored.
    feature.push(("location", Value::Str("complement(4..8)".into())));
    let differs = call("genbank_text", vec![make(&feature, 12)]).unwrap_err();
    assert!(differs.contains("change the location"), "{differs}");
}

#[test]
fn parts_on_other_sequences_are_read_from_the_references_given() {
    let record = &parse(&read("locations.gb")).unwrap()[0];
    let location = Value::Str("join(1..3,complement(J00194.1:2..4))".into());
    let missing = call("feature_seq", vec![record.clone(), location.clone()]).unwrap_err();
    assert!(missing.contains("J00194.1"), "{missing}");
    let references = options(&[("J00194.1", Value::Str("aacgtt".into()))]);
    let seq = call(
        "feature_seq",
        vec![
            record.clone(),
            location,
            options(&[("references", references)]),
        ],
    );
    assert_eq!(plain(&seq.unwrap()), json!("ATGCGT"));
}

/// One record with the lines given after its feature table's heading.
fn with_features(lines: &str) -> String {
    format!(
        "LOCUS       X 12 bp DNA linear SYN 01-JAN-2026\nFEATURES             \
         Location/Qualifiers\n{lines}\nORIGIN\n        1 acgtacgtac gt\n//\n"
    )
}

#[test]
fn what_is_wrong_is_an_error_naming_the_line() {
    let feature = |location: &str| with_features(&format!("     CDS             {location}"));
    let cases: Vec<(String, usize, &str)> = vec![
        (feature("5..q"), 3, "'q' is not a position"),
        (feature("join(1..5,7..9"), 3, "no closing bracket"),
        (feature("0..5"), 3, "count from 1"),
        (feature("9..2"), 3, "starts at 9 after it ends at 2"),
        (feature("5^9"), 3, "not neighbours"),
        (feature("12^1"), 3, "not neighbours"),
        (feature(""), 3, "no location"),
        (feature("99999999999999999999"), 3, "too large"),
        (
            feature(&format!("{}1..2{}", "complement(".repeat(99), ")".repeat(99))),
            3,
            "nested too deeply",
        ),
        (
            with_features("     CDS             1..5\n                     /note=\"open"),
            4,
            "never closed",
        ),
        (
            with_features("     CDS             1..5\n                     /note=\"a\"\n                     stray"),
            5,
            "expected a /qualifier",
        ),
        (
            with_features("").replace("acgtacgtac", "acg!acgtac"),
            5,
            "'!' in the sequence of X",
        ),
        ("not a record\nat all\n".into(), 1, "not a GenBank or EMBL file"),
        ("LOCUS       X 12 DNA\n//\n".into(), 1, "no length"),
        (
            "LOCUS       X 12 bp DNA\nORIGIN\n        1 acgt\n".into(),
            3,
            "ends inside the record",
        ),
        (
            "LOCUS       X 4 bp DNA\nORIGIN\n  1 acgt\nLOCUS       Y 4 bp DNA\n".into(),
            4,
            "before the // line of X",
        ),
        (
            format!("{}and more text\n", with_features("")),
            7,
            "expected another record",
        ),
        ("ID   X; 1 BP\n//\n".into(), 1, "ID line has 2 fields"),
        ("ID   X\n//\n".into(), 1, "does not end in a length"),
        (
            "ID   X; SV 1; linear; DNA; STD; SYN; 4 BP.\nRT   ;\n//\n".into(),
            2,
            "before any RN line",
        ),
    ];
    for (text, line, message) in cases {
        let error = parse(&text).unwrap_err();
        assert!(error.contains(&format!("line {line}: ")), "{error}\n{text}");
        assert!(error.contains(message), "{error}, not {message}");
    }
}

#[test]
fn empty_input_has_no_records() {
    for text in ["", "\n\n", "\r\n"] {
        assert!(parse(text).unwrap().is_empty());
    }
}

#[test]
fn damaged_files_never_panic() {
    for name in FILES {
        let text = read(name);
        for step in [7, 61] {
            for end in (0..text.len().min(4000)).step_by(step * 13) {
                let _ = parse(&text[..end]);
            }
            let damaged: String = text
                .char_indices()
                .map(|(i, c)| if i % (step * 11) == 3 { '(' } else { c })
                .collect();
            let _ = parse(&damaged);
        }
    }
    let _ = parse("LOCUS       é 3 bp é\nCOMMENT é\n é\nORIGIN\n  1 é\n//");
    let _ = parse("ID   é; 3 BP\nFTé\nCCé\n//");
}

#[test]
fn a_doubled_quote_at_a_line_end_is_not_the_closing_one() {
    // Biopython stops at the doubled quote and fails on the next line.
    let text = with_features(
        "     gene            1..5\n                     /note=\"the \"\"long\"\"\n                     \
         one\"",
    );
    let record = &parse(&text).unwrap()[0];
    let notes = field(
        &field(&items(&field(record, "features"))[0], "qualifiers"),
        "note",
    );
    assert_eq!(plain(&notes), json!(["the \"long\" one"]));
}

/// A feature given last is not taken for options, and a misspelt option is
/// named.
#[test]
fn only_options_are_checked_as_options() {
    let run = |code: &str| {
        let tokens = bl_lexer::Lexer::new(code).tokenize().unwrap();
        let program = bl_parser::Parser::new(tokens).parse().unwrap().program;
        let warned = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = warned.clone();
        bl_core::warnings::reset();
        bl_core::warnings::set_sink(Some(std::sync::Arc::new(move |m: &str| {
            sink.lock().unwrap().push(m.to_string())
        })));
        bl_runtime::Interpreter::new().run(&program).unwrap();
        bl_core::warnings::set_sink(None);
        let warned = warned.lock().unwrap();
        format!("{warned:?}")
    };
    let feature = "let rec = {id: \"X\", seq: dna\"ATGAAATAG\"}\n\
                   let f = {type: \"CDS\", location: \"1..9\", qualifiers: {}, mine: 1, dna: 2}\n";
    let quiet = format!("{feature}feature_translate(rec, f)\nfeature_seq(rec, f)\n");
    assert_eq!(run(&quiet), "[]");
    for call in [
        "feature_translate(rec, f, {tabel: 2})",
        "feature_seq(rec, f, {refs: {}})",
        "genbank_text(rec, {fromat: \"embl\"})",
        "protein_properties(\"MK\", {pH: 4})",
        "tm(dna\"GATTACA\", {Na: 4})",
        "parse_blast(\"\", {nohits: true})",
    ] {
        let warned = run(&format!("{feature}{call}\n"));
        assert!(warned.contains("unknown option"), "{call}: {warned}");
    }
}
