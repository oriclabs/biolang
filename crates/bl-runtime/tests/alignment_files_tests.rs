//! Clustal, Stockholm and PHYLIP files against Biopython 1.87
//! (fixtures/alignments/expected.json, from make_expected.py).

use bl_core::value::{RecordMap, Table, Value};
use bl_runtime::builtins::call_builtin;
use serde_json::Value as Json;

fn path(name: &str) -> String {
    let root = env!("CARGO_MANIFEST_DIR");
    format!("{root}/tests/fixtures/alignments/{name}")
}

fn text(name: &str) -> String {
    let text = std::fs::read_to_string(path(name)).unwrap();
    text.replace("\r\n", "\n")
}

fn s(text: &str) -> Value {
    Value::Str(text.to_string())
}

fn options(fields: &[(&str, &str)]) -> Value {
    let map: RecordMap = fields.iter().map(|(k, v)| (k.to_string(), s(v))).collect();
    Value::Record(map.into())
}

fn call(name: &str, args: Vec<Value>) -> Result<Value, String> {
    call_builtin(name, args).map_err(|e| e.into_info().message)
}

fn items(value: &Value) -> Vec<Value> {
    match value {
        Value::List(items) => items.to_vec(),
        other => panic!("expected a List, got {}", other.type_of()),
    }
}

fn field(value: &Value, key: &str) -> Value {
    match value {
        Value::Record(map) => map.get(key).cloned().unwrap_or_else(|| panic!("no {key}")),
        other => panic!("expected a Record, got {}", other.type_of()),
    }
}

fn strings(value: &Value) -> Vec<String> {
    items(value).iter().map(|v| v.to_string()).collect()
}

fn table(value: &Value) -> Table {
    match value {
        Value::Table(table) => table.clone(),
        other => panic!("expected a Table, got {}", other.type_of()),
    }
}

/// The text of the rows of an annotation table for one sequence and tag.
fn tagged(value: &Value, name: &str, tag: &str) -> Vec<String> {
    let table = table(value);
    let rows = table.rows.iter();
    let rows = rows.filter(|r| r[0].to_string() == name && r[1].to_string() == tag);
    rows.map(|r| r[2].to_string()).collect()
}

fn parse(text: &str, opts: &[(&str, &str)]) -> Result<Vec<Value>, String> {
    call("parse_alignments", vec![s(text), options(opts)]).map(|v| items(&v))
}

/// Compares one file with what Biopython read in it, and counts the values.
fn compare(got: &[Value], want: &Json) -> usize {
    let file = want["file"].as_str().unwrap();
    let stockholm = want["format"] == "stockholm";
    let want = want["alignments"].as_array().unwrap();
    assert_eq!(got.len(), want.len(), "{file}");
    let mut count = 0;
    for (got, want) in got.iter().zip(want) {
        let rows = want["rows"].as_array().unwrap();
        let (names, sequences) = (field(got, "names"), field(got, "sequences"));
        let (names, sequences) = (strings(&names), strings(&sequences));
        assert_eq!(names.len(), rows.len(), "{file}");
        assert_eq!(field(got, "n_seqs").as_int(), Some(rows.len() as i64));
        for ((name, sequence), row) in names.iter().zip(&sequences).zip(rows) {
            assert_eq!(name, row["name"].as_str().unwrap(), "{file}");
            // Biopython makes every gap -, and BioLang keeps Stockholm's dots.
            let dashed = sequence.replace('.', "-");
            assert_eq!(dashed, row["sequence"].as_str().unwrap(), "{file} {name}");
            assert_eq!(field(got, "length").as_int(), Some(sequence.len() as i64));
            count += 3;
            if !stockholm {
                continue;
            }
            let about = field(got, "sequence_annotations");
            let accession = tagged(&about, name, "AC");
            // Biopython does not tell its own name from an accession.
            let accession = accession.first().filter(|a| *a != name);
            assert_eq!(accession.map(String::as_str), row["AC"].as_str());
            let organism = tagged(&about, name, "OS");
            assert_eq!(organism.first().map(String::as_str), row["OS"].as_str());
            let links: Vec<&str> = row["DR"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap())
                .collect();
            assert_eq!(tagged(&about, name, "DR"), links);
            count += 3;
            for (tag, marks) in row["residues"].as_object().unwrap() {
                let got = tagged(&field(got, "residue_annotations"), name, tag);
                assert_eq!(got, [marks.as_str().unwrap()]);
                count += 1;
            }
        }
        for (tag, marks) in want["columns"].as_object().unwrap() {
            let columns = field(got, "column_annotations");
            assert_eq!(field(&columns, tag).to_string(), marks.as_str().unwrap());
            count += 1;
        }
        if let Some(marks) = want["conservation"].as_str() {
            assert_eq!(field(got, "conservation").to_string(), marks, "{file}");
            count += 1;
        }
    }
    count
}

#[test]
fn files_read_as_in_biopython() {
    let expected: Json = serde_json::from_str(&text("expected.json")).unwrap();
    let mut count = 0;
    for want in expected["files"].as_array().unwrap() {
        let file = want["file"].as_str().unwrap();
        let Value::Stream(stream) = call("alignments", vec![s(&path(file))]).unwrap() else {
            panic!("not a Stream");
        };
        let streamed: Vec<Value> = stream.collect_all().into_iter().collect();
        count += compare(&streamed, want);
        // With Windows line endings, and without the spaces at line ends.
        let windows = text(file).replace('\n', "\r\n");
        compare(&parse(&windows, &[]).unwrap(), want);
        let lines: Vec<String> = text(file).lines().map(|l| l.trim_end().into()).collect();
        compare(&parse(&lines.join("\n"), &[]).unwrap(), want);
        // Nothing is lost on the way through the format it came in.
        let spaces = file.ends_with(".phy") && text(file).contains("Homo sapie");
        let names: &[(&str, &str)] = if spaces { &[("names", "strict")] } else { &[] };
        let args = vec![Value::List(streamed.into()), options(names)];
        let again = call("alignment_text", args).unwrap();
        compare(&parse(&again.to_string(), &[]).unwrap(), want);
    }
    println!("{count} values compared");
}

#[test]
fn a_stockholm_alignment_is_written_with_all_it_says() {
    for file in ["two_blocks.sto", "RF00500.sto", "PF03487.sto"] {
        let first = call("read_alignment", vec![s(&path(file))]).unwrap();
        let written = call("alignment_text", vec![first.clone()]).unwrap();
        let second = call("parse_alignment", vec![written]).unwrap();
        assert_eq!(first.to_string(), second.to_string());
        for key in ["annotations", "sequence_annotations", "residue_annotations"] {
            let (a, b) = (table(&field(&first, key)), table(&field(&second, key)));
            assert_eq!(a.columns, b.columns);
            assert_eq!(
                format!("{:?}", a.rows),
                format!("{:?}", b.rows),
                "{file} {key}"
            );
        }
    }
    let family = call("read_alignment", vec![s(&path("two_blocks.sto"))]).unwrap();
    assert_eq!(table(&field(&family, "annotations")).num_rows(), 4);
    assert_eq!(strings(&field(&family, "sequences"))[0], "ACDe.fGHKLMN");
}

#[test]
fn what_is_wrong_is_an_error_naming_the_line() {
    let cases: &[(&str, &[(&str, &str)], &str)] = &[
        (
            "ACGT\n",
            &[],
            "line 1: this starts neither a Clustal, a Stockholm, a PHYLIP nor a FASTA file",
        ),
        (
            ">a\nACGT\n>b c\nAC\nG\n",
            &[],
            "line 3: \"b\" has 3 letters and \"a\" has 4, so these sequences are not aligned",
        ),
        (
            ">a\nACGT\n>a\nACGT\n",
            &[],
            "line 3: the sequence \"a\" is there twice",
        ),
        (">\nACGT\n", &[], "line 1: this sequence has no name"),
        (
            ">a\nACGT\n",
            &[("names", "strict")],
            "are for the format \"phylip\"",
        ),
        (
            "ACGT\n",
            &[("format", "fasta")],
            "line 1: a FASTA file starts",
        ),
        (
            "hello\n",
            &[("format", "clustal")],
            "line 1: a Clustal file starts",
        ),
        ("CLUSTAL W\n\n\n", &[], "ends before any sequence"),
        (
            "CLUSTAL W\n\na ACGT\nb ACG\n",
            &[],
            "line 4: \"b\" has 3 columns in this block and the first sequence 4",
        ),
        (
            "CLUSTAL W\n\na ACGT\nb ACGT\n\na ACGT\n",
            &[],
            "\"b\" is missing from this block",
        ),
        (
            "CLUSTAL W\n\na ACGT\nb ACGT\n\nb ACGT\na ACGT\n",
            &[],
            "line 6: \"b\" is where \"a\" should be",
        ),
        (
            "CLUSTAL W\n\na ACGT\nb ACGT\n\na AC\nb AC\nc AC\n",
            &[],
            "line 8: \"c\" is not in the first block",
        ),
        (
            "CLUSTAL W\n\na ACGT\na ACGT\n",
            &[],
            "line 4: the sequence \"a\" is there twice",
        ),
        (
            "CLUSTAL W\n\na AC-T 4\n",
            &[],
            "line 3: the count after \"a\" is 4, and it has 3 letters",
        ),
        (
            "CLUSTAL W\n\na ACGT\n  **x*\n",
            &[],
            "line 4: this is neither",
        ),
        (
            "CLUSTAL W\n\na ACGT\n  *****\n",
            &[],
            "line 4: this is neither",
        ),
        (
            "CLUSTAL W\n\na AC\u{e9}T\n",
            &[],
            "line 3: 'é' cannot be part",
        ),
        ("CLUSTAL W\n\na\n", &[], "line 3: there is no sequence"),
        (
            "# STOCKHOLM 1.0\na ACGT\nb ACG\n//\n",
            &[],
            "line 4: \"b\" has 3 columns and \"a\" has 4",
        ),
        (
            "# STOCKHOLM 1.0\na ACGT\n",
            &[],
            "line 2: the file ends inside an alignment",
        ),
        (
            "# STOCKHOLM 1.0\n//\n",
            &[],
            "line 2: the alignment has no sequences",
        ),
        (
            "# STOCKHOLM 1.0\na AC GT\n//\n",
            &[],
            "line 2: ' ' cannot be part",
        ),
        (
            "# STOCKHOLM 1.0\na ACGT\n#=GC SS HH\n//\n",
            &[],
            "#=GC SS has 2 columns",
        ),
        (
            "# STOCKHOLM 1.0\na ACGT\n#=GR b SS HHHH\n//\n",
            &[],
            "a #=GR line for \"b\", which has no sequence",
        ),
        (
            "# STOCKHOLM 1.0\na ACGT\n#=GX b SS HHHH\n//\n",
            &[],
            "line 3: a line starting #=",
        ),
        (
            "# STOCKHOLM 1.0\na ACGT\n//\nb ACGT\n",
            &[],
            "line 4: a Stockholm alignment starts",
        ),
        (
            " 2 4\na ACGT\n",
            &[],
            "line 2: the file ends after 1 of 2 sequences",
        ),
        (" 2 4\na ACGT\nb ACG\n", &[], "line 3"),
        (
            " 2 4\na ACGT\nb ACGTA\n",
            &[],
            "line 3: \"b\" has 5 columns or more",
        ),
        (
            " 2 4\na ACGT\nb AC.T\n",
            &[],
            "line 3: PHYLIP does not use .",
        ),
        (
            " 2 4\na ACGT\nb ACGT\nc ACGT\n",
            &[],
            "line 4: there is more here than the first line says",
        ),
        (
            " 2 4\na ACGT\na ACGT\n",
            &[],
            "line 3: the sequence \"a\" is there twice",
        ),
        (" 0 4\n", &[], "line 1: an alignment of nothing"),
        (
            " 99999999999 4\na ACGT\n",
            &[],
            "the file ends after 1 of 99999999999",
        ),
        (
            " 1 4\na ACGT\n",
            &[("format", "clustal")],
            "line 1: a Clustal file starts",
        ),
    ];
    for (text, opts, message) in cases {
        let error = parse(text, opts).unwrap_err();
        assert!(error.contains(message), "{text:?}: {error}");
        assert!(error.starts_with("parse_alignments(): "), "{error}");
    }
    let wrong = parse("CLUSTAL W\n\na ACGT\n", &[("names", "strict")]).unwrap_err();
    assert!(wrong.contains("are for the format \"phylip\""), "{wrong}");
    let wrong = parse(" 1 4\na ACGT\n", &[("format", "nexus")]).unwrap_err();
    assert!(wrong.contains("\"stockholm\""), "{wrong}");
}

#[test]
fn a_phylip_file_that_can_be_read_two_ways_is_not_guessed_at() {
    // In blocks this is CCTGG and CCTTT, and one by one CCGCC and GGTTT.
    let text = " 2 5\nA CC\nG CC\nT GG\nTTT\n";
    let error = parse(text, &[]).unwrap_err();
    assert!(
        error.contains("can be read in more than one way"),
        "{error}"
    );
    for (layout, names, sequences) in [
        ("interleaved", ["A", "G"], ["CCTGG", "CCTTT"]),
        ("sequential", ["A", "T"], ["CCGCC", "GGTTT"]),
    ] {
        let read = parse(text, &[("layout", layout)]).unwrap();
        assert_eq!(strings(&field(&read[0], "names")), names);
        assert_eq!(strings(&field(&read[0], "sequences")), sequences);
    }
}

#[test]
fn empty_input_and_the_number_of_alignments() {
    assert!(parse("", &[]).unwrap().is_empty());
    assert!(parse("\n \n", &[("format", "stockholm")])
        .unwrap()
        .is_empty());
    let error = call("parse_alignment", vec![s("")]).unwrap_err();
    assert!(error.contains("there is no alignment here"), "{error}");
    let error = call("read_alignment", vec![s(&path("several.phy"))]).unwrap_err();
    assert!(error.contains("alignments(path) gives them all"), "{error}");
    let marked = format!("\u{feff}{}", text("counts.aln"));
    assert_eq!(parse(&marked, &[]).unwrap().len(), 1);
}

fn alignment(names: &[&str], sequences: &[&str]) -> Value {
    let list = |items: &[&str]| Value::List(items.iter().map(|i| s(i)).collect::<Vec<_>>().into());
    let fields = [("names", list(names)), ("sequences", list(sequences))];
    let map: RecordMap = fields
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
    Value::Record(map.into())
}

#[test]
fn what_a_format_cannot_hold_is_not_written() {
    let cases: &[(&[&str], &[&str], &[(&str, &str)], &str)] = &[
        (&["a"], &["AC", "GT"], &[], "1 names and 2 sequences"),
        (
            &["a", "b"],
            &["AC", "G"],
            &[],
            "\"b\" has 1 columns and \"a\" has 2",
        ),
        (
            &["a", "a"],
            &["AC", "GT"],
            &[],
            "two sequences have the name \"a\"",
        ),
        (&[], &[], &[], "nothing in the alignment"),
        (&["a b"], &["AC"], &[], "has a space in it"),
        (
            &["a b"],
            &["AC"],
            &[("format", "stockholm")],
            "has a space in it",
        ),
        (&["a"], &["A C"], &[], "' ' cannot be part"),
        (
            &["abcdefghijk"],
            &["AC"],
            &[("format", "phylip"), ("names", "strict")],
            "does not fit in the ten letters",
        ),
        (
            &["a(1)"],
            &["AC"],
            &[("format", "phylip"), ("names", "strict")],
            "keeps for trees",
        ),
        (
            &["a"],
            &["AC"],
            &[("format", "stockholm"), ("layout", "sequential")],
            "for the format \"phylip\"",
        ),
    ];
    for (names, sequences, opts, message) in cases {
        let args = vec![alignment(names, sequences), options(opts)];
        let error = call("alignment_text", args).unwrap_err();
        assert!(error.contains(message), "{names:?}: {error}");
    }
    let args = vec![alignment(&["a"], &["AC"]), s("x.txt")];
    let error = call("write_alignment", args).unwrap_err();
    assert!(error.contains("cannot tell the format"), "{error}");
    // A name with a space is what strict PHYLIP has its ten columns for.
    let strict = options(&[("format", "phylip"), ("names", "strict")]);
    let args = vec![alignment(&["Homo sapie", "Mus"], &["A.", "GT"]), strict];
    let written = call("alignment_text", args).unwrap().to_string();
    assert_eq!(written, " 2 2\nHomo sapieA-\nMus       GT\n");
    let read = parse(&written, &[]).unwrap();
    assert_eq!(strings(&field(&read[0], "names")), ["Homo sapie", "Mus"]);
}

#[test]
fn files_are_written_by_their_extension() {
    let dir = std::env::temp_dir().join(format!("bl_alignments_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let made = alignment(&["one", "two"], &["AC-T", "ACGT"]);
    for (name, format) in [
        ("a.aln", "clustal"),
        ("a.sto.gz", "stockholm"),
        ("a.PHY", "phylip"),
    ] {
        let path = s(dir.join(name).to_str().unwrap());
        let count = call("write_alignment", vec![made.clone(), path.clone()]).unwrap();
        assert_eq!(count.as_int(), Some(1));
        let read = call("read_alignment", vec![path]).unwrap();
        assert_eq!(field(&read, "format").to_string(), format);
        assert_eq!(strings(&field(&read, "sequences")), ["AC-T", "ACGT"]);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// The alignment goes on to the builtins for alignments, with its names, and
/// Stockholm's dots are gaps to all of them.
#[test]
fn an_alignment_feeds_the_alignment_builtins() {
    let dots = parse("# STOCKHOLM 1.0\nx AC.T\ny AC.T\nz ACGA\n//\n", &[]).unwrap();
    let dashes = parse("CLUSTAL W\n\nx AC-T\ny AC-T\nz ACGA\n", &[]).unwrap();
    for name in ["consensus", "conservation_scores", "distance_matrix"] {
        let (a, b) = (
            call(name, vec![dots[0].clone()]).unwrap(),
            call(name, vec![dashes[0].clone()]).unwrap(),
        );
        assert_eq!(a.to_string(), b.to_string(), "{name}");
    }
    let consensus = call("consensus", vec![dots[0].clone()]).unwrap();
    assert_eq!(consensus.to_string(), "ACGT");
    let matrix = call("distance_matrix", vec![dots[0].clone()]).unwrap();
    let tree = call("neighbor_joining", vec![matrix]).unwrap().to_string();
    assert!(tree.contains('x') && tree.contains('z'), "{tree}");
    let drawn = call("alignment_view", vec![dots[0].clone()])
        .unwrap()
        .to_string();
    assert!(drawn.contains(">y<"), "{drawn}");
}

#[test]
fn damaged_files_never_panic() {
    for file in [
        "counts.aln",
        "two_blocks.sto",
        "strict.phy",
        "grouped.phy",
        "several.phy",
    ] {
        let whole = text(file);
        for cut in 0..whole.len() {
            if whole.is_char_boundary(cut) {
                let _ = parse(&whole[..cut], &[]);
                // One character changed.
                let mut changed = whole.clone().into_bytes();
                changed[cut] = b" \n9.#\xff"[cut % 6];
                let changed = String::from_utf8_lossy(&changed).into_owned();
                let _ = parse(&changed, &[]);
            }
        }
    }
}

#[test]
fn an_aligned_fasta_of_empty_sequences_is_an_error() {
    let error = call("parse_alignment", vec![s(">a\n>b\n")]).unwrap_err();
    assert!(format!("{error:?}").contains("empty"), "{error:?}");
}
