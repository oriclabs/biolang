//! BLAST and HMMER result files against Biopython 1.87 (fixtures/search/,
//! with expected.json from make_expected.py). The `blastn` files are one
//! search on NCBI's website saved in three layouts, so they are also checked
//! against each other.

use bl_core::value::{RecordMap, Table, Value};
use bl_runtime::search_results::call_search_results_builtin;
use serde_json::{json, Value as Json};

fn fixture(name: &str) -> String {
    format!(
        "{}/tests/fixtures/search/{name}",
        env!("CARGO_MANIFEST_DIR").replace('\\', "/")
    )
}

fn text(name: &str) -> String {
    std::fs::read_to_string(fixture(name))
        .unwrap()
        .replace('\r', "")
}

fn call(name: &str, text: &str, options: &[(&str, Value)]) -> Result<Table, String> {
    let mut args = vec![Value::Str(text.into())];
    if !options.is_empty() {
        let map: RecordMap = options
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect();
        args.push(Value::Record(map.into()));
    }
    match call_search_results_builtin(name, args).map_err(|e| e.into_info().message)? {
        Value::Table(table) => Ok(table),
        other => panic!("expected a Table, got {}", other.type_of()),
    }
}

fn plain(value: &Value) -> Json {
    match value {
        Value::Nil => Json::Null,
        Value::Int(n) => json!(n),
        Value::Float(x) => json!(x),
        Value::Str(s) => json!(s),
        other => panic!("unexpected {}", other.type_of()),
    }
}

/// The rows as JSON objects.
fn rows(table: &Table) -> Vec<Json> {
    (0..table.num_rows())
        .map(|i| {
            let row = table.row_to_record(i);
            row.iter().map(|(k, v)| (k.clone(), plain(v))).collect()
        })
        .collect()
}

fn expected(name: &str) -> Vec<Json> {
    let all: Json = serde_json::from_str(&text("expected.json")).unwrap();
    all[name].as_array().unwrap().clone()
}

/// Compares what Biopython gives with the same cells here; returns how many.
fn compare(name: &str, table: &Table) -> usize {
    let (got, want) = (rows(table), expected(name));
    assert_eq!(got.len(), want.len(), "{name}");
    let mut count = 0;
    for (i, (got, want)) in got.iter().zip(&want).enumerate() {
        for (key, want) in want.as_object().unwrap() {
            // A column the file does not have; Biopython works some out.
            let Some(got) = got.get(key) else { continue };
            // "Not known" is nil here and stays N/A or - in Biopython, which
            // also closes up the spaces of a HMMER description.
            let want = match want.as_str() {
                Some("N/A" | "-") => &Json::Null,
                _ => want,
            };
            let got = match got.as_str() {
                Some(text) if key == "description" => {
                    json!(text.split_whitespace().collect::<Vec<_>>().join(" "))
                }
                _ => got.clone(),
            };
            match (got.as_f64(), want.as_f64()) {
                // serde_json reads a number to within its last digit.
                (Some(a), Some(b)) => assert!(
                    (a - b).abs() <= 1e-14 * b.abs(),
                    "{name} row {i} {key}: {a}, not {b}"
                ),
                _ => assert_eq!(&got, want, "{name} row {i} {key}"),
            }
            count += 1;
        }
    }
    count
}

#[test]
fn tables_and_xml_match_biopython() {
    let no_hits = [("no_hits", Value::Bool(true))];
    let mut count = 0;
    for name in [
        "standard.tsv",
        "custom.txt",
        "blastn.web.txt",
        "blastn.xml",
        "blastp.xml",
        "blastn.xml2",
    ] {
        let table = call("read_blast", &fixture(name), &no_hits).unwrap();
        let compared = compare(name, &table);
        println!("{name}: {compared}");
        count += compared;
        // Text, and a file from Windows, read the same.
        let windows = text(name).replace('\n', "\r\n");
        let again = call("parse_blast", &windows, &no_hits).unwrap();
        assert_eq!(rows(&again), rows(&table), "{name}");
    }
    for name in ["hmm.tblout", "hmm.domtblout"] {
        let table = call("read_hmmer", &fixture(name), &[]).unwrap();
        let compared = compare(name, &table);
        println!("{name}: {compared}");
        count += compared;
        let bare: String = text(name)
            .lines()
            .filter(|l| !l.starts_with('#'))
            .map(|l| format!("{l}\r\n"))
            .collect();
        let again = call("parse_hmmer", &bare, &[]).unwrap();
        assert_eq!(rows(&again), rows(&table), "{name} without its heading");
    }
    assert!(count > 450, "{count} values compared");
    println!("{count} values compared");
}

#[test]
fn the_layouts_of_one_search_agree() {
    let table = rows(&call("read_blast", &fixture("blastn.web.txt"), &[]).unwrap());
    let xml = rows(&call("read_blast", &fixture("blastn.xml"), &[]).unwrap());
    let new = rows(&call("read_blast", &fixture("blastn.xml2"), &[]).unwrap());
    assert_eq!((table.len(), xml.len(), new.len()), (4, 4, 4));
    for i in 0..4 {
        for (key, value) in xml[i].as_object().unwrap() {
            // The new layout gives the accession of the first of several
            // identical sequences, and nothing positive for nucleotides.
            if key != "sacc" && key != "positive" {
                assert_eq!(&new[i][key], value, "row {i} {key}");
            }
        }
        for key in [
            "qseqid", "length", "mismatch", "gapopen", "qstart", "qend", "sstart", "send",
        ] {
            assert_eq!(xml[i][key], table[i][key], "row {i} {key}");
        }
        // Tables are rounded.
        let difference = |key: &str| {
            let a = xml[i][key].as_f64().unwrap();
            (a - table[i][key].as_f64().unwrap()).abs() / a
        };
        assert!(difference("pident") < 1e-5);
        assert!(difference("bitscore") < 5e-3);
        assert!(difference("evalue") < 2e-2);
    }
}

/// NCBI's website ends its XML with a web page's paragraph.
#[test]
fn the_website_tail_is_passed_over() {
    let whole = text("blastn.xml");
    let end = "</BlastOutput>";
    let xml = &whole[..whole.find(end).unwrap() + end.len()];
    let wanted = rows(&call("parse_blast", xml, &[]).unwrap());
    for tail in [
        "\n<p><!--\nQ<b>x\n",
        "\r\n<p>Q<b>x\r\n",
        "\n\n  <p>Q<b>x",
        "<p>Q",
    ] {
        let table = call("parse_blast", &format!("{xml}{tail}"), &[]).unwrap();
        assert_eq!(rows(&table), wanted, "{tail:?}");
    }
}

#[test]
fn queries_without_hits_are_left_out_unless_asked_for() {
    let all = [("no_hits", Value::Bool(true))];
    for (name, with) in [("custom.txt", 4), ("blastp.xml", 5)] {
        let table = call("read_blast", &fixture(name), &[]).unwrap();
        assert_eq!(table.num_rows(), with - 1);
        let table = rows(&call("read_blast", &fixture(name), &all).unwrap());
        let q2 = table.iter().find(|r| r["qseqid"] == "q2").unwrap();
        assert!(q2["sseqid"].is_null() && q2["evalue"].is_null(), "{q2}");
    }
}

#[test]
fn columns_are_named_as_they_were_to_blast() {
    let line = "q1\tA b\t60\t2e-5\t9606;9605\n";
    let given = Value::Str("6 qseqid stitle score evalue staxids".into());
    let table = call("parse_blast", line, &[("columns", given)]).unwrap();
    let want = json!({"qseqid": "q1", "stitle": "A b", "score": 60, "evalue": 2e-5, "staxids": "9606;9605"});
    assert_eq!(rows(&table), [want]);

    let names = ["std", "qlen"].map(|n| Value::Str(n.into())).to_vec();
    let line = text("standard.tsv").lines().next().unwrap().to_string() + "\t60\n";
    let table = call(
        "parse_blast",
        &line,
        &[("columns", Value::List(names.into()))],
    )
    .unwrap();
    assert_eq!(rows(&table)[0]["qlen"], 60);

    let empty = call("parse_blast", "", &[]).unwrap();
    assert_eq!((empty.num_rows(), empty.columns.len()), (0, 12));
    assert_eq!(call("parse_hmmer", "", &[]).unwrap().num_rows(), 0);
}

#[test]
fn psiblast_rounds_have_a_column() {
    let table = rows(&call("read_blast", &fixture("psiblast.txt"), &[]).unwrap());
    let rounds: Vec<&Json> = table.iter().map(|r| &r["iteration"]).collect();
    assert_eq!(rounds, [1, 2, 2]);
}

#[test]
fn what_is_wrong_is_an_error_naming_the_line() {
    let standard = text("standard.tsv");
    let blastp = text("blastp.xml");
    let cases: Vec<(&str, String, &str)> = vec![
        (
            "parse_blast",
            standard.replace("\t16\t5.4", "\t5.4"),
            "line 3: 11 fields, not 12",
        ),
        (
            "parse_blast",
            standard.replace("98.214", "x"),
            "line 1: pident should be a number, got 'x'",
        ),
        (
            "parse_blast",
            standard.replace("\t0.003\t", "\tnan\t"),
            "line 2: evalue",
        ),
        (
            "parse_blast",
            standard.replace('\t', ","),
            "line 1: no tabs",
        ),
        (
            "parse_blast",
            "BLASTP 2.16.0+\n\n".into(),
            "for reading by eye",
        ),
        (
            "parse_blast",
            "\n<!DOCTYPE html PUBLIC>\n<html>".into(),
            "line 2: this is a web page",
        ),
        (
            "parse_blast",
            "<?xml version=\"1.0\"?>\n<other/>\n".into(),
            "not BLAST's",
        ),
        (
            "parse_blast",
            "<?xml version=\"1.0\"?>\n<other>\n</other>".into(),
            "line 2: ",
        ),
        (
            "parse_blast",
            blastp.lines().take(60).collect::<Vec<_>>().join("\n"),
            "line 60: the file ends inside",
        ),
        (
            "parse_blast",
            blastp.replace("<Hsp_evalue>2.5</Hsp_evalue>", ""),
            "this Hsp has no evalue",
        ),
        (
            "parse_blast",
            blastp.replace(">44</Hsp_score", ">4x</Hsp_score"),
            "score is '4x'",
        ),
        (
            "parse_blast",
            blastp.replace("<Hsp_qseq>HFSRQLEE", "<Hsp_qseq>HFSRQLE"),
            "8 letters of align-len",
        ),
        (
            "parse_blast",
            blastp.replace("</Hit_id>", "</Hit_ix>"),
            "line 29: ",
        ),
        (
            "parse_hmmer",
            text("hmm.tblout").replace("  3.1e-33", "        x"),
            "line 4: evalue should be a number, got 'x'",
        ),
        (
            "parse_hmmer",
            "a - b - 1e-5 10.0 0.0\n".into(),
            "line 1: 7 fields, not the 18",
        ),
        (
            "parse_hmmer",
            "a - 10 b - 12 0.0\n".into(),
            "line 1: 7 fields, not the 22",
        ),
        (
            "parse_hmmer",
            "# target name  accession  query name accession  hmmfrom hmm to\n".into(),
            "nhmmer",
        ),
        (
            "parse_hmmer",
            "#target name accession query name accession mdl mdl from\n".into(),
            "Infernal",
        ),
        (
            "parse_hmmer",
            text("hmm.tblout") + &text("hmm.domtblout"),
            "a second kind of table",
        ),
    ];
    for (function, input, message) in cases {
        let error = call(function, &input, &[]).unwrap_err();
        assert!(error.contains(message), "{error}, not {message}");
    }
    let twice = Value::Str("qseqid qseqid".into());
    let error = call("parse_blast", &standard, &[("columns", twice)]).unwrap_err();
    assert!(error.contains("names qseqid twice"), "{error}");
}

#[test]
fn damaged_files_never_panic() {
    for name in [
        "blastn.xml",
        "blastn.xml2",
        "blastp.xml",
        "custom.txt",
        "hmm.domtblout",
    ] {
        let whole = text(name);
        for end in (0..whole.len()).step_by(97) {
            let _ = call("parse_blast", &whole[..end], &[]);
            let _ = call("parse_hmmer", &whole[..end], &[]);
        }
    }
}
