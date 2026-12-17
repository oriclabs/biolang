//! Aligned FASTA as an alignment, and a Matrix as a table and as JSON.

use bl_core::value::Value;
use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::Interpreter;

fn run(source: &str) -> Result<Value, String> {
    let tokens = Lexer::new(source)
        .tokenize()
        .map_err(|e| e.into_info().message)?;
    let parsed = Parser::new(tokens)
        .parse()
        .map_err(|e| e.into_info().message)?;
    assert!(!parsed.has_errors(), "{:?}", parsed.errors);
    Interpreter::new()
        .run(&parsed.program)
        .map_err(|e| e.into_info().message)
}

fn holds(source: &str) {
    assert_eq!(run(source), Ok(Value::Bool(true)), "{source}");
}

fn file(name: &str, text: &str) -> String {
    let path = std::env::temp_dir().join(format!("bl_{}_{name}", std::process::id()));
    std::fs::write(&path, text).unwrap();
    path.to_string_lossy().replace('\\', "/")
}

const ALIGNED: &str = ">one the first\nACGTAC\nGTACGT\n\n>two\nACGAACGTAC-T\n>three\nTCGAACGTGCGT\n>four\nTCGAATGTGCGT\n";

#[test]
fn a_fasta_table_is_an_alignment() {
    let path = file("aligned.fa", ALIGNED);
    let start = format!("let a = read_alignment({path:?})\nlet t = read_fasta({path:?})\n");
    for check in [
        "a.names == [\"one\", \"two\", \"three\", \"four\"] and a.length == 12",
        "distance_matrix(t, {model: \"k80\"}) == distance_matrix(a, {model: \"k80\"})",
        "distance_matrix(t).row_names == a.names",
        "to_newick(neighbor_joining(t, {model: \"k80\"})) == to_newick(neighbor_joining(a, {model: \"k80\"}))",
        "conservation_scores(t) == conservation_scores(a)",
        "parse_alignment(alignment_text(a)) == a",
    ] {
        holds(&format!("{start}{check}"));
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn unequal_lengths_are_named() {
    let path = file("unequal.fa", ">one\nACGT\n>two\nACGT\n>three\nACG\n");
    for (call, said) in [
        (
            format!("read_alignment({path:?})"),
            "line 5: \"three\" has 3",
        ),
        (
            format!("distance_matrix(read_fasta({path:?}))"),
            "\"three\" has 3 letters and \"one\" has 4",
        ),
        (
            format!("neighbor_joining(read_fasta({path:?}), {{model: \"k80\"}})"),
            "\"three\" has 3 letters",
        ),
        (
            "distance_matrix(table([{a: 1}, {a: 2}]))".to_string(),
            "a column seq",
        ),
    ] {
        let message = run(&call).expect_err(&call);
        assert!(message.contains(said), "{call}: {message}");
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn a_matrix_keeps_its_numbers_and_names() {
    for check in [
        "json_parse(json_stringify(matrix([[1 / 3, 2], [0.1, 1e-9]]))) == [[1 / 3, 2.0], [0.1, 1e-9]]",
        "json_parse(json_stringify({m: matrix([[1 / 3]])})).m == [[1 / 3]]",
        "json_parse(json_stringify(set([1, 2]))) == [1, 2]",
        "json_parse(json_stringify(sparse_matrix([[0, 1.5], [0, 0]]))).data == [1.5]",
        "colnames(to_table(matrix([[1, 2]]))) == [\"V1\", \"V2\"]",
        "colnames(to_table(distance_matrix([\"ACGT\", \"ACGA\"]))) == [\"name\", \"seq1\", \"seq2\"]",
        "col(to_table(distance_matrix([\"ACGT\", \"ACGA\"])), \"name\") == [\"seq1\", \"seq2\"]",
        "col(to_table(distance_matrix([\"ACGT\", \"ACGA\"])), \"seq2\") == [0.25, 0.0]",
    ] {
        holds(check);
    }
    let path = file("names.fa", ">name\nACGT\n>b\nACGA\n");
    holds(&format!(
        "colnames(to_table(distance_matrix(read_fasta({path:?})))) == [\"row\", \"name\", \"b\"]"
    ));
    std::fs::remove_file(path).unwrap();
    let said = run("write_csv(matrix([[1]]), \"never.csv\")").unwrap_err();
    assert!(said.contains("to_table()"), "{said}");
}
