//! Core language behaviour that used to be wrong: record equality, filtered
//! comprehensions, enum variants in `match`, where builtin errors point, and
//! integer overflow.

use bl_core::error::{BioLangError, ErrorKind};
use bl_core::value::Value;
use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::Interpreter;

fn run(code: &str) -> Result<Value, BioLangError> {
    let tokens = Lexer::new(code).tokenize().unwrap();
    let parsed = Parser::new(tokens).parse().unwrap();
    assert!(parsed.errors.is_empty(), "{code}: {:?}", parsed.errors);
    Interpreter::new().run(&parsed.program)
}

fn shown(code: &str) -> String {
    match run(code) {
        Ok(value) => format!("{value}"),
        Err(error) => panic!("`{code}` failed: {error}"),
    }
}

// ── records compare by content ──────────────────────────────────────────

#[test]
fn records_with_the_same_fields_are_equal() {
    assert_eq!(shown("{a: 1, b: \"x\"} == {a: 1, b: \"x\"}"), "true");
    assert_eq!(shown("let r = {a: 1}\nr == r"), "true");
    assert_eq!(shown("{a: 1} != {a: 1}"), "false");
}

#[test]
fn field_order_does_not_affect_record_equality() {
    assert_eq!(shown("{a: 1, b: 2} == {b: 2, a: 1}"), "true");
}

#[test]
fn records_that_differ_are_not_equal() {
    assert_eq!(shown("{a: 1} == {a: 2}"), "false");
    assert_eq!(shown("{a: 1} == {b: 1}"), "false");
    assert_eq!(shown("{a: 1} == {a: 1, b: 2}"), "false");
    assert_eq!(shown("{a: 1} == 1"), "false");
}

#[test]
fn equality_reaches_into_nested_records_and_lists() {
    assert_eq!(shown("[{a: 1}, {a: 2}] == [{a: 1}, {a: 2}]"), "true");
    assert_eq!(shown("{a: {b: [1, 2]}} == {a: {b: [1, 2]}}"), "true");
    assert_eq!(shown("{a: {b: [1, 2]}} == {a: {b: [1, 3]}}"), "false");
}

// ── comprehensions with a filter ────────────────────────────────────────

#[test]
fn a_list_comprehension_takes_an_if_filter() {
    assert_eq!(
        shown("let xs = [1, 2, 3]\n[x * 2 for x in xs if x > 1]"),
        "[4, 6]"
    );
    assert_eq!(shown("[x for x in [1, 2, 3, 4] if x % 2 == 0]"), "[2, 4]");
}

#[test]
fn a_conditional_value_still_works_at_the_head_of_a_comprehension() {
    assert_eq!(shown("[x if x > 1 else 0 for x in [1, 2, 3]]"), "[0, 2, 3]");
    assert_eq!(
        shown("[x if x > 1 else 0 for x in [1, 2, 3] if x < 3]"),
        "[0, 2]"
    );
}

#[test]
fn a_map_comprehension_takes_an_if_filter() {
    // The key is an expression in a comprehension: here the loop variable.
    assert_eq!(
        shown(
            "let m = {x: len(x) for x in [\"a\", \"bb\", \"ccc\"] if len(x) > 1}
len(keys(m))"
        ),
        "2"
    );
}

// ── enum variants in match ──────────────────────────────────────────────

const COLOR: &str = "enum Color { Red, Green, Blue }\n";

#[test]
fn a_bare_variant_in_a_match_arm_matches_only_that_variant() {
    for (value, expected) in [("Red", "red"), ("Green", "green"), ("Blue", "blue")] {
        let code = format!(
            "{COLOR}match {value} {{ Red => \"red\", Green => \"green\", Blue => \"blue\" }}"
        );
        assert_eq!(shown(&code), expected, "{value}");
    }
}

#[test]
fn a_variant_arm_falls_through_to_a_later_catch_all() {
    let code = format!("{COLOR}match Blue {{ Red => \"red\", other => \"not red\" }}");
    assert_eq!(shown(&code), "not red");
    let code = format!("{COLOR}match Blue {{ Red => \"red\", _ => \"not red\" }}");
    assert_eq!(shown(&code), "not red");
}

#[test]
fn a_variant_of_another_enum_with_the_same_name_does_not_match() {
    let code = "enum Light { On, Off }\nlet light = On\nenum Switch { On, Off }\n\
                match light { On => \"switch on\", _ => \"something else\" }";
    assert_eq!(shown(code), "something else");
}

#[test]
fn a_variant_with_fields_is_built_by_calling_it() {
    let shape = "enum Shape { Dot, Circle(radius), Rect(width, height) }
";
    let area = "fn area(s) { match s { Circle(r) => r * r * 3, Rect(w, h) => w * h, _ => 0 } }
";
    assert_eq!(shown(&format!("{shape}type(Circle(2))")), "Enum");
    assert_eq!(shown(&format!("{shape}{area}area(Circle(2))")), "12");
    assert_eq!(shown(&format!("{shape}{area}area(Rect(3, 4))")), "12");
    assert_eq!(shown(&format!("{shape}{area}area(Dot)")), "0");
    // Passed as a function, it builds the same value.
    assert_eq!(
        shown(&format!("{shape}{area}[1, 2] |> map(Circle) |> map(area)")),
        "[3, 12]"
    );
}

#[test]
fn a_variant_with_fields_is_built_however_it_is_called() {
    let setup = "enum Shape { Dot, Circle(radius), Rect(width, height) }
                 fn area(s) { match s { Circle(r) => r * r * 3, Rect(w, h) => w * h, _ => 0 } }
";
    for call in [
        "Circle(radius: 2)",
        "Rect(height: 4, width: 3)",
        "Rect(3, height: 4)",
        "2 |> Circle()",
        "2.Circle()",
    ] {
        assert_eq!(shown(&format!("{setup}area({call})")), "12", "{call}");
    }
    // Through a record field, which is how a variant of an imported module is reached.
    assert_eq!(
        shown(&format!(
            "{setup}let shapes = {{Circle: Circle}}
area(shapes.Circle(2))"
        )),
        "12"
    );
    // Named fields land in the order the variant declares them.
    assert_eq!(
        shown(&format!(
            "{setup}match Rect(height: 4, width: 3) {{ Rect(w, h) => [w, h], _ => [] }}"
        )),
        "[3, 4]"
    );
}

#[test]
fn a_variant_built_with_the_wrong_fields_is_an_error() {
    let setup = "enum Shape { Dot, Circle(radius), Rect(width, height) }
";
    for call in [
        "Circle()",
        "Circle(1, 2)",
        "Rect(1)",
        "Circle(size: 2)",
        "Rect(1, width: 2)",
    ] {
        let error = run(&format!("{setup}{call}")).expect_err(call).to_string();
        assert!(error.contains("Shape::"), "{call}: {error}");
    }
}

#[test]
fn a_plain_name_in_a_match_arm_still_binds_the_value() {
    assert_eq!(shown("match 5 { n => n + 1 }"), "6");
    assert_eq!(shown("let limit = 10\nmatch 5 { limit => limit + 1 }"), "6");
}

// ── builtin errors say where ────────────────────────────────────────────

#[test]
fn an_error_from_a_builtin_points_at_the_call() {
    let code = "let x = 1\nlet y = int(\"abc\")";
    let error = run(code).unwrap_err();
    let span = error.span.expect("the error has no location");
    assert_eq!(&code[span.start..span.end], "int(\"abc\")");
}

#[test]
fn an_error_from_a_piped_builtin_points_at_the_call() {
    let code = "let x = 1\n\"abc\" |> int()";
    let error = run(code).unwrap_err();
    let span = error.span.expect("the error has no location");
    assert!(span.start >= code.find('\n').unwrap(), "{span:?}");
}

#[test]
fn an_error_from_a_builtin_passed_as_a_function_has_a_location() {
    let error = run("let x = 1\n[\"abc\"] |> map(int)").unwrap_err();
    assert!(error.span.is_some(), "{error}");
}

// ── integers do not wrap ────────────────────────────────────────────────

fn overflows(code: &str) {
    match run(code) {
        Err(error) => {
            assert_eq!(error.kind, ErrorKind::TypeError, "{code}: {error}");
            assert!(error.message.contains("overflow"), "{code}: {error}");
            assert!(error.span.is_some(), "{code}: no location");
        }
        Ok(value) => panic!("`{code}` returned {value}"),
    }
}

const MAX: &str = "9223372036854775807";

#[test]
fn integer_arithmetic_reports_overflow_instead_of_wrapping() {
    overflows(&format!("{MAX} + 1"));
    overflows(&format!("0 - {MAX} - 2"));
    overflows(&format!("{MAX} * 2"));
    overflows("2 ** 64");
    overflows("2 ** 4294967296");
    overflows(&format!("let low = 0 - {MAX} - 1\n-low"));
}

#[test]
fn dividing_the_smallest_integer_by_minus_one_is_an_error_not_a_crash() {
    // `/` gives a Float, which holds 2^63; idiv() is the Int division.
    overflows(&format!("let low = 0 - {MAX} - 1\nidiv(low, -1)"));
    assert_eq!(
        shown(&format!("let low = 0 - {MAX} - 1\nlow / -1")),
        "9223372036854775808.0"
    );
    assert_eq!(shown(&format!("let low = 0 - {MAX} - 1\nlow % -1")), "0");
}

#[test]
fn shifting_by_an_impossible_amount_is_an_error() {
    overflows("1 << 64");
    overflows("1 << 70");
    overflows("1 << -1");
    overflows("1 >> 64");
    overflows("1 >> -1");
}

#[test]
fn arithmetic_within_range_is_unchanged() {
    assert_eq!(shown(&format!("{MAX} - 1 + 1")), MAX);
    assert_eq!(shown("2 ** 62"), "4611686018427387904");
    assert_eq!(shown("1 << 62"), "4611686018427387904");
    assert_eq!(shown("-8 >> 1"), "-4");
    assert_eq!(shown("7 / 2"), "3.5");
    assert_eq!(shown("idiv(7, 2)"), "3");
    assert_eq!(shown("7 % 3"), "1");
    assert_eq!(shown("2 ** -1"), "0.5");
    assert_eq!(shown("2.0 ** 64"), "18446744073709551616.0");
}

#[test]
fn a_negated_power_negates_the_result() {
    assert_eq!(shown("-2 ** 2"), "-4");
    assert_eq!(shown("(-2) ** 2"), "4");
    assert_eq!(shown("2 ** -2"), "0.25");
    assert_eq!(shown("-2 * 3"), "-6");
    assert_eq!(shown("-2 + 3"), "1");
    assert_eq!(shown("let xs = [1, 2]\n-xs[0] + 5"), "4");
}

#[test]
fn a_range_too_long_to_count_is_refused() {
    let error = run(&format!("for i in (0 - {MAX})..{MAX} {{ }}")).unwrap_err();
    assert!(error.message.contains("too large"), "{error}");
}

// ── gzip files with more than one member ────────────────────────────────

#[cfg(feature = "native")]
#[test]
fn a_gzipped_table_with_two_members_is_read_to_the_end() {
    use std::io::Write;
    let dir = std::env::temp_dir().join(format!("bl-two-members-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("calls.csv.gz");
    let mut bytes = Vec::new();
    for part in ["id,depth\na,1\n", "b,2\nc,3\n"] {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(part.as_bytes()).unwrap();
        bytes.extend(encoder.finish().unwrap());
    }
    std::fs::write(&path, bytes).unwrap();
    let file = path.to_string_lossy().replace('\\', "/");

    assert_eq!(shown(&format!("nrow(read_csv(\"{file}\"))")), "3");
    assert_eq!(shown(&format!("len(collect(csv(\"{file}\")))")), "3");

    let plain = dir.join("calls.csv").to_string_lossy().replace('\\', "/");
    shown(&format!("gunzip(\"{file}\", \"{plain}\")"));
    assert_eq!(
        std::fs::read_to_string(dir.join("calls.csv")).unwrap(),
        "id,depth\na,1\nb,2\nc,3\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// ── diff_expr refuses input it would have to guess at ───────────────────

fn refuses(code: &str, expected: &str) {
    let error = run(code).unwrap_err();
    assert!(error.message.contains(expected), "{code}: {error}");
}

const COUNTS: &str =
    "let counts = [{gene: \"A\", s1: 10, s2: 12, s3: 11, s4: 50, s5: 48, s6: 52}] |> to_table()\n";

#[test]
fn diff_expr_reports_a_small_sample_p_value_from_the_t_distribution() {
    let code =
        format!("{COUNTS}let r = diff_expr(counts, [0, 0, 0, 1, 1, 1])\ncol(r, \"pvalue\")[0]");
    let Value::Float(p) = run(&code).unwrap() else {
        panic!("expected a Float");
    };
    assert!((p - 9.234389714073774e-05).abs() < 1e-10, "{p}");
}

#[test]
fn diff_expr_refuses_a_missing_count() {
    let code = "let counts = [{gene: \"A\", s1: 10, s2: nil, s3: 11, s4: 50}] |> to_table()\n\
                diff_expr(counts, [0, 0, 1, 1])";
    refuses(code, "needs a number for every sample");
}

#[test]
fn diff_expr_refuses_group_labels_other_than_zero_and_one() {
    refuses(
        &format!("{COUNTS}diff_expr(counts, [0, 0, 1, 1, 2, 2])"),
        "labelled 0 and 1",
    );
}

#[test]
fn diff_expr_takes_group_labels_that_are_floats() {
    let fit = |groups: &str| shown(&format!("{COUNTS}diff_expr(counts, {groups})"));
    assert_eq!(
        fit("[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]"),
        fit("[0, 0, 0, 1, 1, 1]")
    );
    refuses(
        &format!("{COUNTS}diff_expr(counts, [0, 0, 0, 1, 1, 0.5])"),
        "got Float",
    );
}

#[test]
fn diff_expr_refuses_a_label_count_that_does_not_match_the_samples() {
    refuses(
        &format!("{COUNTS}diff_expr(counts, [0, 0, 1, 1])"),
        "one label per sample column",
    );
}

#[test]
fn diff_expr_finds_the_gene_column_wherever_it_is() {
    // Built from records, the columns are a1 a2 b1 b2 name: the names come last.
    let code = "let counts = [{name: \"TP53\", a1: 10, a2: 12, b1: 50, b2: 48}, \
                {name: \"MYC\", a1: 20, a2: 21, b1: 20, b2: 22}] |> to_table()\n\
                let r = diff_expr(counts, [0, 0, 1, 1])\n\
                [col(r, \"gene\"), col(r, \"mean_a\"), col(r, \"mean_b\")]";
    assert_eq!(shown(code), "[[TP53, MYC], [11.0, 20.5], [49.0, 21.0]]");
}

#[test]
fn diff_expr_refuses_a_table_with_two_text_columns() {
    let code = "let counts = [{name: \"TP53\", biotype: \"coding\", a1: 10, a2: 12, b1: 50, b2: 48}] |> to_table()\n\
                diff_expr(counts, [0, 0, 1, 1])";
    refuses(code, "these columns all hold text: name, biotype");
}

// ── records keep the order their fields were written in ─────────────────

fn columns(code: &str) -> Vec<String> {
    match run(code) {
        Ok(Value::Table(table)) => table.columns.clone(),
        other => panic!("`{code}` did not give a table: {other:?}"),
    }
}

#[test]
fn from_records_keeps_the_written_column_order() {
    let code = "from_records([{gene: \"A\", ctrl: 1, treat: 2, zeta: 3, alpha: 4}])";
    let expected = ["gene", "ctrl", "treat", "zeta", "alpha"];
    // A hash map gave a different order from one run, and one map, to the next.
    for _ in 0..20 {
        assert_eq!(columns(code), expected);
    }
}

#[test]
fn a_table_row_becomes_a_record_in_column_order() {
    let code = "let t = from_records([{z: 1, m: 2, a: 3}])\nfrom_records(t |> map(|r| r))";
    assert_eq!(columns(code), ["z", "m", "a"]);
}

#[test]
fn a_record_literal_keeps_its_fields_in_written_order() {
    let record = match run("{z: 1, m: 2, a: 3}") {
        Ok(Value::Record(record)) => record,
        other => panic!("{other:?}"),
    };
    let keys: Vec<&str> = record.keys().map(String::as_str).collect();
    assert_eq!(keys, ["z", "m", "a"]);
}

// ── reduce takes its initial value either side of the function ──────────

/// `xs |> reduce(0, f)` worked, but the same call written directly,
/// `reduce(xs, 0, f)`, tried to call 0.
#[test]
fn reduce_called_directly_takes_the_initial_value_before_or_after_the_function() {
    assert_eq!(shown("reduce([1, 2, 3], 0, |acc, n| acc + n)"), "6");
    assert_eq!(shown("reduce([1, 2, 3], |acc, n| acc + n, 10)"), "16");
    assert_eq!(shown("[1, 2, 3] |> reduce(0, |acc, n| acc + n)"), "6");
    assert_eq!(shown("reduce(1..4, 0, |acc, n| acc + n)"), "6");
}

/// `\{` in an f-string is a literal brace. The lexer turned it into a plain
/// `{` before the parser saw it, so the parser opened an interpolation there.
#[test]
fn an_escaped_brace_in_an_f_string_is_text() {
    let s = |code: &str| match run(code).unwrap() {
        Value::Str(s) => s,
        other => panic!("expected a string, got {other:?}"),
    };
    assert_eq!(s("let n = 3\nf\"\\{n\\} is {n}\""), "{n} is 3");
    assert_eq!(s(r#"f"set: \{{1 + 1}\}""#), "set: {2}");
    assert_eq!(s(r#"f"a\\b {1}""#), r"a\b 1");
    assert_eq!(s(r#"f"tab:{join([\"x\", \"y\"], \"\t\")}""#), "tab:x\ty");
}

/// A `0` before the width pads with zeros, as in Python: `{n:03}` is `007`.
/// It was read as part of the width and padded with spaces, so a script that
/// numbered reads `ecoli_lacZ_{i:03}` wrote `ecoli_lacZ_  7`.
#[test]
fn a_zero_before_the_width_pads_with_zeros() {
    let s = |code: &str| match run(code).unwrap() {
        Value::Str(s) => s,
        other => panic!("expected a string, got {other:?}"),
    };
    assert_eq!(s(r#"f"{7:03}""#), "007");
    assert_eq!(s(r#"f"{-7:04}""#), "-007");
    assert_eq!(s(r#"f"{3.14159:08.2f}""#), "00003.14");
    assert_eq!(s(r#"f"{1234:03}""#), "1234");
    // A string is filled with zeros on the right, as Python does.
    assert_eq!(s(r#"f"{"ab":05}""#), "ab000");
    // An explicit alignment says where the zeros go.
    assert_eq!(s(r#"f"{7:<03}""#), "700");
    // Width 0 alone is still no width at all.
    assert_eq!(s(r#"f"{7:0}""#), "7");
}

// ── a stream that cannot be read to the end says so ────────────────────

/// A file in a fresh temporary directory, its path quoted for BioLang.
fn temp_file(name: &str, text: &str) -> String {
    let dir = std::env::temp_dir().join(format!("bl-stream-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    format!("{:?}", path.to_string_lossy().replace('\\', "/"))
}

fn failure(code: &str) -> String {
    match run(code) {
        Ok(value) => panic!("`{code}` gave {value} where it should fail"),
        Err(error) => error.into_info().message,
    }
}

/// A FASTQ file cut off part way through a record read as a shorter file:
/// the reader treated a parse error as the end of the data.
#[test]
fn a_truncated_fastq_is_an_error_not_a_shorter_file() {
    let path = temp_file("cut.fastq", "@r0\nACGT\n+\nIIII\n@r1\nACGT");
    let message = failure(&format!("len(collect(read_fastq({path})))"));
    assert!(message.contains("record 2"), "{message}");
    assert!(message.contains("not valid FASTQ"), "{message}");

    let good = temp_file("good.fastq", "@r0\nACGT\n+\nIIII\n@r1\nTTGA\n+\nIIII\n");
    assert_eq!(shown(&format!("len(collect(read_fastq({good})))")), "2");
}

/// A read with fewer quality scores than bases was accepted, though every
/// base needs its score: the record is damaged.
#[test]
fn a_fastq_read_whose_quality_and_sequence_lengths_differ_is_an_error() {
    let path = temp_file(
        "short-quality.fastq",
        "@r0\nACGT\n+\nIIII\n@r1\nACGT\n+\nII\n",
    );
    let message = failure(&format!("len(collect(read_fastq({path})))"));
    assert!(
        message.contains("record 2 ('r1') has 4 bases but 2 quality scores"),
        "{message}"
    );
}

/// A file that is not FASTQ at all read as an empty one.
#[test]
fn a_file_that_is_not_fastq_is_an_error_not_an_empty_one() {
    let path = temp_file("zip.fastq", "PK\u{3}\u{4}not a fastq file\n");
    let message = failure(&format!("count(read_fastq({path}))"));
    assert!(message.contains("record 1"), "{message}");
}

/// An error in the function a lazy `map` or `filter` calls ended the stream
/// quietly, so `count` gave 0.
#[test]
fn an_error_in_a_lazy_map_or_filter_is_raised() {
    let path = temp_file("map.fastq", "@r0\nACGT\n+\nIIII\n");
    let message = failure(&format!("read_fastq({path}) |> map(|r| r.nope) |> count()"));
    assert!(message.contains("nope"), "{message}");
    let message = failure(&format!(
        "read_fastq({path}) |> filter(|r| r.nope > 1) |> count()"
    ));
    assert!(message.contains("nope"), "{message}");
    // ...and an error in the source reaches the end of the pipeline.
    let cut = temp_file("mapcut.fastq", "@r0\nACGT\n+\nIIII\n@r1\nAC");
    let message = failure(&format!("read_fastq({cut}) |> map(|r| r.id) |> collect()"));
    assert!(message.contains("not valid FASTQ"), "{message}");
}

/// An error raised in a generator ended its stream quietly.
#[test]
fn an_error_in_a_generator_is_raised() {
    let message = failure("fn* gen() {\n  yield 1\n  error(\"broken\")\n}\ncollect(gen())");
    assert!(message.contains("broken"), "{message}");
}

/// A lazy `map` on a stream ran its function ahead of demand on a worker
/// thread, so a function with side effects ran more times than values were
/// taken, and kept running after the pipeline had finished.
#[test]
fn a_lazy_map_runs_its_function_once_per_value_taken() {
    let log = temp_file("calls.txt", "");
    let code = format!(
        "let taken = to_stream(range(0, 100))\n\
           |> map(|x| {{\n append_text({log}, \"x\")\n x\n }})\n\
           |> filter(|x| x % 2 == 0)\n\
           |> take(3)\n\
         sleep(100)\n\
         [taken, len(read_text({log}))]"
    );
    // 0, 2 and 4 are taken: the function ran for 0 through 4.
    assert_eq!(shown(&code), "[[0, 2, 4], 5]");
}

/// Keys with the same count came out in hash order, which changed from run
/// to run. They keep the order they first appear in.
#[test]
fn count_by_breaks_ties_by_first_appearance() {
    assert_eq!(
        shown(
            "count_by([\"h\", \"c\", \"f\", \"c\", \"a\", \"g\", \"b\", \"e\", \"d\"], \"x\") \
             |> map(|r| r.key)"
        ),
        "[c, h, f, a, g, b, e, d]"
    );
}

/// Each cell's type was guessed on its own, so a chromosome column holding
/// 7, 17 and X became a "mixed" column of Ints and a Str, with a mean. A
/// column with any text in it is text, as R and pandas read it.
#[test]
fn a_csv_column_with_any_text_in_it_is_text() {
    let path = temp_file("chr.csv", "gene,chr,n\nA,7,1\nB,17,2\nC,X,\nD,,4\n");
    let code = format!(
        "let t = csv({path})\n\
         [t |> map(|r| type(r.chr)), t |> map(|r| r.chr), t |> map(|r| type(r.n))]"
    );
    assert_eq!(
        shown(&code),
        "[[Str, Str, Str, Nil], [7, 17, X, nil], [Int, Int, Nil, Int]]"
    );
}

/// `read_vcf` dropped the FORMAT and sample columns, and the genotype
/// questions looked for GT in INFO, where it never is: `is_het` was always
/// false and `het_hom_ratio` 0. They read the first sample's GT.
#[test]
fn genotype_questions_read_the_first_samples_gt() {
    let vcf = "##fileformat=VCFv4.2\n\
               #CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tS1\n\
               1\t10\t.\tA\tG\t50\tPASS\tDP=10\tGT:DP\t0/1:10\n\
               1\t20\t.\tC\tT\t50\tPASS\tDP=10\tDP:GT\t9:1|1\n\
               1\t30\t.\tG\tA\t50\tPASS\t.\tGT\t0/0\n\
               1\t40\t.\tT\tC\t50\tPASS\tDP=3\tGT\t1/2\n\
               1\t50\t.\tT\tC\t50\tPASS\tDP=3\n";
    let path = temp_file("gt.vcf", vcf);
    let code = format!(
        "let vs = read_vcf({path})\n\
         [vs |> map(|v| v.genotype), vs |> map(|v| is_het(v)), vs |> map(|v| v.is_hom_alt), \
          vs |> map(|v| is_hom_ref(v)), het_hom_ratio(vs), het_hom_ratio(to_table(vs))]"
    );
    assert_eq!(
        shown(&code),
        "[[0/1, 1|1, 0/0, 1/2, nil], [true, false, false, true, false], \
         [false, true, false, false, false], [false, false, true, false, false], 2.0, 2.0]"
    );
}

/// `write_vcf` wrote a variant read from a file with its INFO as
/// `_raw=DP=10`, and dropped its genotype.
#[test]
fn a_vcf_read_and_written_keeps_its_info_and_genotypes() {
    let vcf = "##fileformat=VCFv4.2\n\
               #CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tS1\n\
               1\t10\trs1\tA\tG\t50\tPASS\tDP=10;DB\tGT:DP\t0/1:10\n\
               1\t20\t.\tC\tT\t40\tPASS\t.\tGT\t1|1\n";
    let input = temp_file("in.vcf", vcf);
    let output = temp_file("out.vcf", "");
    let code = format!(
        "write_vcf(read_vcf({input}), {output})\n\
         split(trim(read_text({output})), \"\\n\") |> filter(|l| !starts_with(l, \"##\"))"
    );
    assert_eq!(
        shown(&code),
        "[#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tSAMPLE, \
         1\t10\trs1\tA\tG\t50\tPASS\tDP=10;DB\tGT\t0/1, \
         1\t20\t.\tC\tT\t40\tPASS\t.\tGT\t1|1]"
    );
}

/// `to_table` refused the List of Variants that `read_vcf` returns. A table of
/// them has the VCF columns, and writes back out as the same VCF.
#[test]
fn a_list_of_variants_becomes_a_table_and_back() {
    let vcf = "##fileformat=VCFv4.2\n\
               #CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tS1\n\
               1\t10\trs1\tA\tG\t50\tPASS\tDP=10;DB\tGT\t0/1\n\
               2\t20\t.\tC\tT\t40\tq10\t.\tGT\t1|1\n";
    let input = temp_file("table.vcf", vcf);
    let output = temp_file("table-out.vcf", "");
    let code = format!(
        "let t = to_table(read_vcf({input}))\n\
         write_vcf(t, {output})\n\
         [columns(t), t |> map(|r| r.info), t |> map(|r| r.genotype), \
          read_vcf({output}) |> map(|v| [v.pos, v.filter, v.genotype])]"
    );
    assert_eq!(
        shown(&code),
        "[[chrom, pos, id, ref, alt, qual, filter, info, genotype], [DP=10;DB, .], \
         [0/1, 1|1], [[10, PASS, 0/1], [20, q10, 1|1]]]"
    );
}

/// `read_fasta` made every sequence DNA, so a protein file gave proteins a
/// GC content. A record is Protein when it has a letter no nucleotide code
/// uses, RNA when it has U and no T.
#[test]
fn read_fasta_types_proteins_and_rna() {
    let fasta = ">p1 protein\nMEEPQSDPSVEPPLSQETFSDLWKLL\n\
                 >d1 dna\nACGTNNRYACGT\n\
                 >r1 rna\nACGUACGU\n\
                 >x1 masked dna\nACGTXXXXACGT\n";
    let path = temp_file("mixed.fasta", fasta);
    let code = format!(
        "[read_fasta({path}) |> map(|r| type(r.seq)), fasta({path}) |> map(|r| r.gc) |> collect()]"
    );
    assert_eq!(
        shown(&code),
        "[[Protein, DNA, RNA, DNA], [nil, 0.5, 0.5, 0.5]]"
    );
}

// ── an error in an imported module is shown at its own line ─────────────

/// Run `main` as the file main.bl beside a module lib/qc.bl holding `module`,
/// and give its error as a front end shows it.
fn error_with_module(module: &str, main: &str) -> String {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("lib")).unwrap();
    std::fs::write(dir.path().join("lib").join("qc.bl"), module).unwrap();
    let tokens = Lexer::new(main).tokenize().unwrap();
    let parsed = Parser::new(tokens).parse().unwrap();
    let mut interpreter = Interpreter::new();
    interpreter.set_current_file(Some(dir.path().join("main.bl")));
    let error = interpreter.run(&parsed.program).unwrap_err();
    error.format_with_source(main)
}

const QC: &str = "# qc helpers\n\nfn shout(x) {\n  upper(x)\n}\n\nfn apply_to(g, v) {\n  g(v)\n}\n";

/// The error was placed at the module's byte offsets in the main file's
/// text: `upper(x)` on line 4 of lib/qc.bl was shown as `let b = 2`.
#[test]
fn an_error_in_an_imported_function_is_shown_in_the_module() {
    let shown = error_with_module(QC, "import \"lib/qc.bl\"\nlet a = 1\nlet b = 2\nshout(5)\n");
    assert!(shown.contains("at line 4, column 3 of "), "{shown}");
    assert!(shown.contains("qc.bl\n  |   upper(x)"), "{shown}");

    // A closure from the main file, called by the module, fails in the main file.
    let shown = error_with_module(
        QC,
        "import \"lib/qc.bl\"\nlet f = |x| upper(x)\napply_to(f, 5)\n",
    );
    assert!(
        shown.contains("at line 2, column 13\n  | let f = |x| upper(x)"),
        "{shown}"
    );

    // Code the module runs as it loads.
    let shown = error_with_module("let ok = 1\nlet bad = upper(5)\n", "import \"lib/qc.bl\"\n");
    assert!(shown.contains("at line 2, column 11 of "), "{shown}");
}

// ── ties keep a fixed order ──────────────────────────────────────────────

/// Groups with equal totals came out of a HashMap, in a different order on
/// each run. They now keep the order first seen.
#[test]
fn variant_summary_keeps_tied_groups_in_the_order_first_seen() {
    let order = shown(
        r#"let v = ["chr7", "chr2", "chrX", "chr1", "chr12", "chrY"] |> map(|c| variant(c, 100, "A", "G"))
variant_summary(v) |> map(|r| r.group) |> join(" ")"#,
    );
    assert_eq!(order, "chr7 chr2 chrX chr1 chr12 chrY");
}

/// Gene sets with the same p-value came out of a HashMap, in a different
/// order on each run. They now keep the order given, as a list or a record.
#[test]
fn enrich_keeps_tied_gene_sets_in_the_order_given() {
    let names = ["zeta", "alpha", "mid", "beta", "omega", "gamma"];
    let listed: Vec<String> = names
        .iter()
        .enumerate()
        .map(|(i, name)| format!(r#"{{name: "{name}", genes: ["A", "X{i}"]}}"#))
        .collect();
    let order = shown(&format!(
        r#"enrich(["A", "B"], [{}], 100) |> map(|r| r.term) |> join(" ")"#,
        listed.join(", ")
    ));
    assert_eq!(order, names.join(" "));

    let record: Vec<String> = names
        .iter()
        .enumerate()
        .map(|(i, name)| format!(r#"{name}: ["A", "X{i}"]"#))
        .collect();
    let code = format!("let sets = {{{}}}\n", record.join(", "));
    let order = shown(&format!(
        r#"{code}enrich(["A", "B"], sets, 100) |> map(|r| r.term) |> join(" ")"#
    ));
    assert_eq!(order, names.join(" "));
}

/// `tpm(counts_table, lengths_table)` was documented but never reached: the
/// list form answered first and refused the tables.
#[test]
fn tpm_accepts_a_table_of_counts_and_a_table_of_lengths() {
    let tpm = shown(
        r#"let counts = table({gene: ["a", "b"], count: [10, 20]})
let lengths = table({gene: ["a", "b"], length: [1000, 2000]})
tpm(counts, lengths) |> map(|r| r.gene + "=" + str(round(r.tpm))) |> join(" ")"#,
    );
    // Reads per kilobase are 10 and 10, so each gene has half a million.
    assert_eq!(tpm, "a=500000 b=500000");
    assert_eq!(shown("tpm([10, 20], [1000, 2000]) |> len()"), "2");
}

// ── kmer_count counts nucleotides ───────────────────────────────────────

#[test]
fn kmer_count_reads_u_as_t() {
    // An RNA's k-mers are those of its DNA: GU and UA were dropped, every
    // window that held a U broken by it.
    let counts = |seq: &str| {
        shown(&format!(
            "kmer_count({seq}, 2) |> map(|r| r.kmer + \"=\" + str(r.count)) |> sort() |> join(\" \")"
        ))
    };
    assert_eq!(counts("rna\"ACGUACGU\""), counts("dna\"ACGTACGT\""));
    assert_eq!(counts("\"ACGUACGU\""), "AC=4 CG=2 TA=1");
}

#[test]
fn kmer_count_refuses_text_that_is_not_nucleotides() {
    // A protein's letters gave an empty table. M is a nucleotide code (A or
    // C); E is not.
    let message = run("kmer_count(\"MEEPQSDPSV\", 2)")
        .unwrap_err()
        .to_string();
    assert!(
        message.contains("'E'") && message.contains("protein"),
        "{message}"
    );
    // Ambiguity codes and gaps are nucleotide text: they only break windows.
    assert_eq!(shown("kmer_count(\"ACNGG-TT\", 2) |> len()"), "3");
}

// ── variant functions ────────────────────────────────────────────────────

const VARIANTS: &str = r#"let v = [
  variant({chrom: "chr1", pos: 100, ref: "A", alt: "G", quality: 50.0, filter: "PASS"}),
  variant({chrom: "chr1", pos: 200, ref: "TA", alt: "T,TAA", quality: 20.0, filter: "LowQual"}),
  variant({chrom: "chr2", pos: 300, ref: "AC", alt: "GT", quality: 30.0, filter: "PASS"}),
  variant({chrom: "chr2", pos: 400, ref: "C", alt: "*", quality: 40.0, filter: "PASS"}),
  variant({chrom: "chr2", pos: 500, ref: "GCC", alt: "GC", quality: 60.0, filter: "LowQual"})
]
"#;

/// It grouped by chromosome whatever field was named.
#[test]
fn variant_summary_groups_by_the_field_named() {
    for input in ["v", "to_table(v)"] {
        assert_eq!(
            shown(&format!(
                r#"{VARIANTS}variant_summary({input}, "filter") |> map(|r| f"{{r.group}}:{{r.total}}:{{r.snps}}:{{r.indels}}:{{r.other}}") |> join(" ")"#
            )),
            "PASS:3:1:0:2 LowQual:2:0:2:0",
            "{input}"
        );
        assert_eq!(
            shown(&format!(
                r#"{VARIANTS}variant_summary({input}) |> map(|r| f"{{r.group}}:{{r.total}}") |> join(" ")"#
            )),
            "chr2:3 chr1:2",
            "{input}"
        );
        assert!(shown(&format!(
            r#"{VARIANTS}try {{ variant_summary({input}, "nothing") }} catch e {{ str(e) }}"#
        ))
        .contains("no variant has a field 'nothing'"));
    }
}

/// An MNP was an INDEL, and `*` a SNP.
#[test]
fn every_variant_function_gives_a_variant_the_same_kind() {
    let kinds = "SNP INDEL MNP OTHER INDEL";
    for input in ["v", "to_table(v)"] {
        assert_eq!(
            shown(&format!(
                r#"{VARIANTS}classify_variants({input}) |> map(|r| r.variant_type) |> join(" ")"#
            )),
            kinds
        );
    }
    assert_eq!(
        shown(&format!(
            r#"{VARIANTS}len(filter_by(v, "is_snp", "==", true))"#
        )),
        "1"
    );
    assert_eq!(
        shown(&format!(
            r#"{VARIANTS}count_where(v, "variant_type", "==", "INDEL")"#
        )),
        "2"
    );
}

/// TA>T,TAA was trimmed as one text, giving T>T,TA: another variant.
#[test]
fn normalize_variant_trims_all_the_alleles_of_a_site_together() {
    let normal = |reference: &str, alt: &str| {
        shown(&format!(
            r#"let r = normalize_variant(table({{pos: [100], ref: ["{reference}"], alt: ["{alt}"]}}))[0]
f"{{r.pos}} {{r.ref}} {{r.alt}}""#
        ))
    };
    assert_eq!(normal("TA", "T,TAA"), "100 TA T,TAA");
    assert_eq!(normal("CTA", "CT,CTAA"), "101 TA T,TAA");
    assert_eq!(normal("GCC", "GC"), "100 GC G");
    assert_eq!(normal("ATG", "ACG"), "101 T C");
    assert_eq!(normal("CAG", "*,CG"), "100 CAG *,CG");
    assert_eq!(normal("CAG", "<DEL>"), "100 CAG <DEL>");
}

/// Some took only a table and the others only what read_vcf() gives.
#[test]
fn variant_functions_take_a_list_or_a_table() {
    for call in [
        "variant_stats(X).total",
        "nrow(normalize_variant(X))",
        "nrow(decompose_mnp(X))",
        "nrow(filter_pass(X))",
        "nrow(vcf_filter(X, 30))",
        "len(allele_freq(X))",
        "tstv_ratio(X)",
        "nrow(variant_summary(X, \"chrom\"))",
        "len(classify_variants(X))",
    ] {
        let of = |input: &str| shown(&format!("{VARIANTS}{}", call.replace('X', input)));
        assert_eq!(of("v"), of("to_table(v)"), "{call}");
        assert_eq!(
            of("v"),
            of("rename(to_table(v), \"ref\", \"ref_\")"),
            "{call} with ref_"
        );
    }
    assert_eq!(shown(&format!("{VARIANTS}nrow(decompose_mnp(v))")), "6");
}

/// A default was used for any value of another type: 4.0 samples meant 2.
#[test]
fn an_optional_argument_is_used_or_refused_but_never_ignored() {
    let setup = r#"let t = table({gene: ["a", "b", "c"], s1: [20, 20, 1], s2: [20, 20, 1], s3: [20, 1, 1], s4: [20, 1, 1]})
let s = dna"ACGTTGCAACGGTTAACCGGATATCGACGTTGCAACGG"
"#;
    let of = |call: &str| shown(&format!("{setup}{call}"));
    for (call, whole, default) in [
        ("nrow(filter_low_counts(t, 10, X))", "4", "2"),
        ("len(kmer_count(s, 2, X))", "3", "0"),
        ("len(sketch(s, X, 5))", "4", "21"),
        ("len(sketch(s, 4, X))", "5", "1000"),
        ("nrow(gc_bias(s, X))", "10", "100"),
        ("nrow(read_length_hist([1, 5, 9, 12], X))", "3", "20"),
        ("nrow(slice(t, X, 3))", "2", "0"),
        ("nrow(slice(t, 0, X))", "1", "3"),
    ] {
        let with = |value: &str| of(&call.replace('X', value));
        assert_eq!(with(whole), with(&format!("{whole}.0")), "{call}");
        assert_eq!(with("nil"), with(default), "{call} with nil");
        for bad in ["1.5", "-1", "\"4\""] {
            let code = format!("{setup}{}", call.replace('X', bad));
            assert!(run(&code).is_err(), "{call} took {bad}");
        }
    }
    assert_eq!(of("nrow(filter_low_counts(t, 10, 4))"), "1");
    for call in [
        "pnorm(1.0, \"0\", 1.0)",
        "cpg_islands(s, 200, \"0.5\")",
        "pwm_scan(s, [[1.0, 0.0, 0.0, 0.0]], \"x\")",
        "primer_design(s, 2, 30, {min_tm: \"50\"})",
        "bootstrap([1.0, 2.0], \"mean\", \"many\")",
    ] {
        assert!(run(&format!("{setup}{call}")).is_err(), "{call}");
    }
    assert_eq!(of("pnorm(0.0, nil, nil)"), of("pnorm(0.0)"));
}
