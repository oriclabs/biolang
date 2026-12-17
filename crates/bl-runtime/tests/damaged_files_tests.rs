//! Files as users have them: cut short by a failed copy, with blank lines or
//! Windows line endings, or with text where a number belongs. Each is read
//! right or is an error that says where, as a table and as a stream alike. A
//! damaged file must never read as a shorter one.
#![cfg(feature = "native")]

use bl_core::value::Value;
use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::Interpreter;
use std::io::Write;

fn run(code: &str) -> Result<Value, String> {
    let tokens = Lexer::new(code).tokenize().map_err(|e| e.to_string())?;
    let program = Parser::new(tokens).parse().map_err(|e| e.to_string())?;
    Interpreter::new()
        .run(&program.program)
        .map_err(|e| e.into_info().message)
}

struct Folder(tempfile::TempDir);

impl Folder {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn file(&self, name: &str, bytes: impl AsRef<[u8]>) -> String {
        let path = self.0.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        path.to_string_lossy().replace('\\', "/")
    }
}

fn gzip(text: &str) -> Vec<u8> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), Default::default());
    encoder.write_all(text.as_bytes()).unwrap();
    encoder.finish().unwrap()
}

/// A format's name and 2,000 records of it, different enough that half of
/// their gzip is not all of them.
fn formats() -> Vec<(&'static str, String)> {
    let lines = |make: &dyn Fn(usize) -> String| (0..2000).map(make).collect::<String>();
    let bases = |i: usize| -> String {
        (0..40)
            .map(|j| "ACGT".as_bytes()[(i * 31 + j * j * 7 + i * j) % 4] as char)
            .collect()
    };
    let quality = "I".repeat(40);
    vec![
        (
            "sam",
            lines(&|i| {
                format!(
                    "r{i}\t0\tchr1\t{}\t60\t40M\t*\t0\t0\t{}\t{quality}\n",
                    i + 1,
                    bases(i)
                )
            }),
        ),
        (
            "vcf",
            lines(&|i| format!("chr1\t{}\t.\tA\tG\t{}\tPASS\tDP={i}\n", i * 7 + 1, i % 90)),
        ),
        (
            "bed",
            lines(&|i| format!("chr1\t{}\t{}\tpeak{i}\n", i * 9, i * 9 + 5)),
        ),
        (
            "gff",
            lines(&|i| {
                format!(
                    "chr1\t.\tgene\t{}\t{}\t.\t+\t.\tID=g{i}\n",
                    i * 9 + 1,
                    i * 9 + 5
                )
            }),
        ),
        (
            "bedgraph",
            lines(&|i| format!("chr1\t{}\t{}\t{}.5\n", i * 9, i * 9 + 5, i % 13)),
        ),
        (
            "fastq",
            lines(&|i| format!("@r{i}\n{}\n+\n{quality}\n", bases(i))),
        ),
        (
            "csv",
            format!("a,b\n{}", lines(&|i| format!("{i},{}\n", bases(i)))),
        ),
    ]
}

fn counts(format: &str, path: &str) -> [Result<Value, String>; 2] {
    [
        run(&format!("len(read_{format}(\"{path}\"))")),
        run(&format!(
            "count({format}(\"{path}\"{}))",
            if format == "csv" {
                ", {stream: true}"
            } else {
                ""
            }
        )),
    ]
}

#[test]
fn line_endings_blank_lines_and_gzip_do_not_matter() {
    let folder = Folder::new();
    for (format, text) in formats() {
        for (name, bytes) in [
            ("plain", text.clone().into_bytes()),
            ("windows", text.replace('\n', "\r\n").into_bytes()),
            ("no_end", text.trim_end().as_bytes().to_vec()),
            ("blank", format!("{text}\n\n\n").into_bytes()),
        ] {
            let path = folder.file(&format!("{name}.{format}"), bytes);
            for count in counts(format, &path) {
                assert_eq!(count, Ok(Value::Int(2000)), "{name}.{format}");
            }
        }
        let path = folder.file(&format!("x.{format}.gz"), gzip(&text));
        for count in counts(format, &path) {
            assert_eq!(count, Ok(Value::Int(2000)), "x.{format}.gz");
        }
    }
}

#[test]
fn a_gzipped_file_cut_short_is_an_error_as_a_table_and_as_a_stream() {
    let folder = Folder::new();
    for (format, text) in formats() {
        let whole = gzip(&text);
        let path = folder.file(&format!("cut.{format}.gz"), &whole[..whole.len() / 2]);
        for count in counts(format, &path) {
            assert!(count.is_err(), "{format}: {count:?}");
        }
    }
}

#[test]
fn a_last_line_cut_short_is_an_error_that_names_it() {
    let folder = Folder::new();
    for (format, cut) in [
        ("sam", "r9\t0\tchr1\t5\t60\t40M\t*\t0"),
        ("vcf", "chr1\t99\t."),
        ("bed", "chr1\t99"),
        ("gff", "chr1\t.\tgene\t1"),
        ("bedgraph", "chr1\t99\t100"),
    ] {
        let (_, text) = formats().into_iter().find(|(f, _)| *f == format).unwrap();
        let path = folder.file(&format!("cut.{format}"), format!("{text}{cut}"));
        for count in counts(format, &path) {
            let message = count.unwrap_err();
            assert!(message.contains("line 2001: "), "{format}: {message}");
        }
    }
}

#[test]
fn a_fasta_file_starts_with_a_header_and_its_spaces_are_no_bases() {
    let folder = Folder::new();
    let path = folder.file("a.fasta", "\n>a x y\nAC GT\nac\tgt \n\n>b\nA\n");
    assert_eq!(
        run(&format!("read_fasta(\"{path}\").length"))
            .unwrap()
            .to_string(),
        "[8, 1]"
    );
    let path = folder.file("b.fasta", "ACGT\n");
    for code in ["nrow(read_fasta", "count(fasta"] {
        let message = run(&format!("{code}(\"{path}\"))")).unwrap_err();
        assert!(message.contains("begins with '>'"), "{message}");
    }
}

// ── CSV ────────────────────────────────────────────────────────────────

fn csv(text: &str) -> Result<String, String> {
    let folder = Folder::new();
    let path = folder.file("x.csv", text);
    let table = run(&format!(
        "json_stringify(to_records(read_csv(\"{path}\")), {{indent: 0}})"
    ));
    let table = table.or_else(|_| run(&format!("str(to_records(read_csv(\"{path}\")))")));
    table.map(|v| {
        v.to_string()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join("")
    })
}

fn cell(text: &str, row: usize, column: &str) -> Value {
    let folder = Folder::new();
    let path = folder.file("x.csv", text);
    let table = run(&format!("read_csv(\"{path}\").{column}[{row}]")).unwrap();
    let stream = run(&format!(
        "collect(csv(\"{path}\", {{stream: true}}))[{row}].{column}"
    ))
    .unwrap();
    assert_eq!(table.to_string(), stream.to_string(), "{text}");
    table
}

#[test]
fn a_quoted_value_may_hold_line_breaks_separators_and_quotes() {
    let text = "a,b\n\"x\ny\",1\n\"p, q\",2\n\"say \"\"hi\"\"\",3\n";
    assert_eq!(cell(text, 0, "a"), Value::Str("x\ny".into()));
    assert_eq!(cell(text, 1, "a"), Value::Str("p, q".into()));
    assert_eq!(cell(text, 2, "a"), Value::Str("say \"hi\"".into()));
    assert_eq!(cell(text, 2, "b"), Value::Int(3));
}

#[test]
fn a_quote_inside_a_value_is_a_character_like_any_other() {
    assert_eq!(
        cell("a,b\n5\" end,1\n3\" end,2\n", 0, "a"),
        Value::Str("5\" end".into())
    );
}

#[test]
fn a_quote_that_never_closes_and_a_row_too_long_are_errors() {
    assert!(csv("a,b\n\"x,1\n2,3\n")
        .unwrap_err()
        .contains("line 2: a value opens with a quote"));
    assert!(csv("a,b\n1,2\n1,2,3\n")
        .unwrap_err()
        .contains("line 3: the row has more values"));
    // Separators at a row's end, and values left out, are not.
    assert!(csv("a,b\n1,2,,\n1\n").is_ok());
}

#[test]
fn comment_lines_are_passed_when_they_are_named() {
    let folder = Folder::new();
    for (name, text) in [
        ("two.csv", "# a note\na,b\n1,2\n# more\n3,4\n"),
        ("three.csv", "# a note\na,b,c\n1,2,0\n# more\n3,4,0\n"),
    ] {
        let path = folder.file(name, text);
        for read in [
            "read_csv(PATH, {comment: \"#\"}).b",
            "collect(csv(PATH, {stream: true, comment: \"#\"})) |> map(|r| r.b)",
        ] {
            let code = read.replace("PATH", &format!("\"{path}\""));
            assert_eq!(shown(&code), "[2, 4]", "{code}");
        }
        let message = shown(&format!("read_csv(\"{path}\")"));
        assert!(message.contains("use {comment: \"#\"}"), "{message}");
    }
    let path = folder.file("sets.gmt", "# made up\ns1\tabout\tg1\tg2\n");
    assert_eq!(shown(&format!("len(read_gmt(\"{path}\"))")), "1");
}

#[test]
fn row_names_written_by_r_get_a_column() {
    let text = "a,b\n\"g1\",1,2\n\"g2\",3,4\n";
    assert_eq!(cell(text, 1, "row_names"), Value::Str("g2".into()));
    assert_eq!(cell(text, 1, "a"), Value::Int(3));
    assert_eq!(cell(text, 1, "b"), Value::Int(4));
}

#[test]
fn a_text_column_keeps_its_text() {
    let folder = Folder::new();
    let path = folder.file("x.csv", "id\n007\n1e5\nTRUE\n1.50\nABC\n\"8\"\n");
    assert_eq!(
        run(&format!("read_csv(\"{path}\").id"))
            .unwrap()
            .to_string(),
        "[007, 1e5, TRUE, 1.50, ABC, 8]"
    );
}

#[test]
fn what_write_csv_writes_read_csv_reads_back() {
    let folder = Folder::new();
    let path = folder.file("x.csv", "");
    let code = format!(
        "let t = table([{{\"a,b\": \"x\\ny\", c: \"p, \\\"q\\\"\"}}])\nwrite_csv(t, \"{path}\")\n\
         let back = read_csv(\"{path}\")\n[colnames(back) == colnames(t), back.c[0] == t.c[0], back[0][\"a,b\"] == t[0][\"a,b\"]]"
    );
    assert_eq!(run(&code).unwrap().to_string(), "[true, true, true]");
}

// ── Tables other programs write ───────────────────────────────────────

fn shown(code: &str) -> String {
    match run(code) {
        Ok(value) => value.to_string(),
        Err(error) => format!("error: {error}"),
    }
}

#[test]
fn featurecounts_keeps_fractions_and_refuses_text() {
    let table = |row: &str| {
        format!(
            "parse_featurecounts(\"# Program\\nGeneid\\tChr\\tStart\\tEnd\\tStrand\\tLength\\ta.bam\\tb.bam\\n{row}\\n\")"
        )
    };
    let row = table("g1\\t1\\t1\\t9\\t+\\t9\\t12\\t0.5");
    assert_eq!(shown(&format!("{row}[\"a.bam\"]")), "[12]");
    assert_eq!(shown(&format!("{row}[\"b.bam\"]")), "[0.5]");
    for bad in [
        "g1\\t1\\t1\\t9\\t+\\t9\\t12",
        "g1\\t1\\t1\\t9\\t+\\t9\\t12\\tx",
    ] {
        assert!(shown(&table(bad)).contains("line 3: "), "{bad}");
    }
}

#[test]
fn salmon_gene_lengths_keep_their_fractions() {
    let table = |row: &str| {
        format!("parse_salmon(\"Name\\tLength\\tEffectiveLength\\tTPM\\tNumReads\\n{row}\\n\")")
    };
    assert_eq!(
        shown(&format!("{}.length", table("g1\\t1023.5\\t900\\t1\\t2"))),
        "[1023.5]"
    );
    assert_eq!(
        shown(&format!("{}.length", table("t1\\t1023\\t900\\t1\\t2"))),
        "[1023]"
    );
    assert!(shown(&table("t1\\t1023\\t900\\t1")).contains("line 2: it has 4 columns"));
    // A path where the text belongs is not an empty table.
    assert!(shown("parse_salmon(\"quant.sf\")").starts_with("error: "));
}

#[test]
fn other_text_tables_refuse_lines_they_cannot_read() {
    for (code, why) in [
        ("parse_gtf(\"1\\tx\\tgene\\t1\\t9\\n\")", "it has 5 columns"),
        (
            "parse_gtf(\"1\\tx\\tgene\\ta\\t9\\t.\\t+\\t.\\tgene_id 1\\n\")",
            "the start is 'a'",
        ),
        ("vcf_parse(\"1\\t5\\t.\\tA\\n\")", "it has 4 columns"),
        (
            "load_ppi(\"p1 p2 score\\nA B 900\\nA C x\\n\")",
            "line 3: the score is 'x'",
        ),
        ("parse_gmt(\"set1 text gene1 gene2\\n\")", "it has no tabs"),
        (
            "parse_sumstats(\"CHR\\tBP\\tP\\n1\\t5\\n\")",
            "a row has 2 columns",
        ),
    ] {
        let message = shown(code);
        assert!(
            message.starts_with("error: ") && message.contains(why),
            "{code}: {message}"
        );
    }
    assert_eq!(
        shown("nrow(load_ppi(\"p1 p2 score\\nA B 900\\nA C 10\\n\"))"),
        "1"
    );
}

#[test]
fn maxquant_files_have_their_columns() {
    let folder = Folder::new();
    let header = "Protein IDs\tGene names\tLFQ intensity a\tReverse";
    let good = folder.file("good.txt", format!("{header}\nP1\tG\t5.5\t\nP2\tH\t\t+\n"));
    assert_eq!(shown(&format!("load_maxquant(\"{good}\").a")), "[5.5]");
    for (name, text, why) in [
        (
            "cut.txt",
            format!("{header}\nP1\tG\n"),
            "line 2: it has 2 columns",
        ),
        ("text.txt", format!("{header}\nP1\tG\tx\t\n"), "is 'x'"),
        ("other.txt", "a\tb\n1\t2\n".to_string(), "Protein IDs"),
        (
            "none.txt",
            "Protein IDs\tGene names\nP1\tG\n".to_string(),
            "no column starts with",
        ),
    ] {
        let message = shown(&format!("load_maxquant(\"{}\")", folder.file(name, text)));
        assert!(
            message.starts_with("error: ") && message.contains(why),
            "{name}: {message}"
        );
    }
}

#[test]
fn a_10x_matrix_is_read_whole_or_not_at_all() {
    let read = |matrix: &str, barcodes: &str| {
        let folder = Folder::new();
        folder.file("barcodes.tsv", barcodes);
        folder.file("features.tsv", "E1\tA\tx\nE2\tB\tx\n");
        let path = folder.file("matrix.mtx", matrix);
        let path = path.trim_end_matches("/matrix.mtx").to_string();
        let dense = run(&format!("len(read_10x(\"{path}\").var_names)"))
            .or_else(|_| run(&format!("read_10x(\"{path}\")")))
            .map(|_| ());
        let sparse = run(&format!("read_10x_sparse(\"{path}\")")).map(|_| ());
        assert_eq!(dense.is_ok(), sparse.is_ok(), "{matrix}");
        dense.err().unwrap_or_default()
    };
    let banner = "%%MatrixMarket matrix coordinate integer general\n%\n";
    let cells = "c1\nc2\nc3\n";
    assert_eq!(read(&format!("{banner}2 3 2\n1 1 5\n2 3 1\n"), cells), "");
    assert_eq!(
        read(
            "%%MatrixMarket matrix coordinate pattern general\n2 3 1\n1 1\n",
            cells
        ),
        ""
    );
    for (entries, cells, why) in [
        ("2 3 2\n1 1 5\n", cells, "has 1 entries, and says it has 2"),
        ("2 3 2\n1 1 5\n2 3\n", cells, "line 5: '2 3' should hold"),
        ("2 3 1\n1 x 5\n", cells, "the column is 'x'"),
        (
            "2 3 1\n3 1 5\n",
            cells,
            "the row is 3, and the matrix has 1 to 2",
        ),
        (
            "2 3 1\n1 1 5\n",
            "c1\n",
            "has 1 names, but the matrix has 3 columns",
        ),
    ] {
        let message = read(&format!("{banner}{entries}"), cells);
        assert!(message.contains(why), "{entries}: {message}");
    }
}

// ── Writing ───────────────────────────────────────────────────────────

#[test]
fn a_stream_can_be_written_to_the_file_it_is_read_from() {
    let folder = Folder::new();
    for (format, text) in formats() {
        if !matches!(format, "bed" | "vcf" | "gff" | "fastq") {
            continue;
        }
        for (name, bytes) in [
            (format!("a.{format}"), text.clone().into_bytes()),
            (format!("a.{format}.gz"), gzip(&text)),
        ] {
            let path = folder.file(&name, bytes);
            run(&format!(
                "{format}(\"{path}\") |> write_{format}(\"{path}\")"
            ))
            .unwrap();
            for count in counts(format, &path) {
                assert_eq!(count, Ok(Value::Int(2000)), "{name}");
            }
        }
    }
    let left = std::fs::read_dir(folder.0.path()).unwrap().count();
    assert_eq!(left, 8, "no temporary files stay behind");
}

#[test]
fn a_write_that_fails_leaves_the_file_that_was_there() {
    let folder = Folder::new();
    let whole = gzip(&formats().into_iter().find(|(f, _)| *f == "bed").unwrap().1);
    let cut = folder.file("cut.bed.gz", &whole[..whole.len() / 2]);
    let path = folder.file("out.bed", "chr1\t1\t2\n");
    assert!(run(&format!("bed(\"{cut}\") |> write_bed(\"{path}\")")).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "chr1\t1\t2\n");
}

#[test]
fn a_gz_name_gives_a_gzipped_file() {
    let folder = Folder::new();
    let (_, reads) = formats().into_iter().find(|(f, _)| *f == "fastq").unwrap();
    let reads = folder.file("a.fastq", reads);
    let out = folder.file("out.gz", "");
    for (code, read) in [
        ("write_csv(table([{a: 1}]), OUT)", ""),
        ("write_tsv(table([{a: 1}]), OUT)", ""),
        ("trim_reads(IN, OUT)", "fastq"),
    ] {
        let code = code
            .replace("OUT", &format!("\"{out}\""))
            .replace("IN", &format!("\"{reads}\""));
        run(&code).unwrap();
        let bytes = std::fs::read(&out).unwrap();
        assert_eq!(bytes[..2], [0x1f, 0x8b], "{code}");
        if !read.is_empty() {
            assert_eq!(
                run(&format!("count({read}(\"{out}\"))")),
                Ok(Value::Int(2000))
            );
        }
    }
}

#[test]
fn numbers_come_back_from_json_as_they_were() {
    for number in [
        "123456789.12345679",
        "0.1",
        "1e-300",
        "2.2250738585072014e-308",
    ] {
        assert_eq!(
            shown(&format!("parse_json(\"[{number}]\")[0] == {number}")),
            "true",
            "{number}"
        );
    }
}

/// Formats of other programs, cut at 23 places each: the whole table or an
/// error. SAS, SPSS and mzML files gave the rows that were left.
#[test]
fn a_cut_file_of_another_program_is_not_a_shorter_one() {
    let folder = Folder::new();
    let fixtures = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/");
    for (reader, fixture) in [
        ("read_sas", "sas/dm.sas7bdat"),
        ("read_sas", "sas/iris.sas7bdat"),
        ("read_xpt", "sas/dm_v5.xpt"),
        ("read_xpt", "sas/dm_v8.xpt"),
        ("read_mzml", "mzml/tiny.pwiz.1.1.mzML"),
        ("read_genbank", "genbank/U49845.gb"),
        ("read_excel", "excel/outbreak.xlsx"),
        ("read_h5ad", "h5ad/csr_gzip.h5ad"),
        ("read_bam", "browser_reads.bam"),
    ] {
        let bytes = std::fs::read(format!("{fixtures}{fixture}")).unwrap();
        let extension = fixture.rsplit('.').next().unwrap();
        let read = |name: &str, bytes: &[u8]| {
            let path = folder.file(&format!("{name}.{extension}"), bytes);
            run(&format!("str({reader}(\"{path}\"))")).map(|v| v.to_string())
        };
        let whole = read("whole", &bytes).unwrap_or_else(|e| panic!("{fixture}: {e}"));
        let mut errors = 0;
        for part in 1..24 {
            let end = bytes.len() * part / 24;
            match read("cut", &bytes[..end]) {
                Ok(table) => assert_eq!(table, whole, "{fixture} cut at {end}"),
                Err(_) => errors += 1,
            }
        }
        // The last bytes of an mzML file are an index nobody needs.
        assert!(errors >= 15, "{fixture}: {errors} errors");
    }
}

/// `separator` was taken for `sep` by the documentation only, and `skip` by
/// nothing: the first gave a table of one column.
#[test]
fn read_csv_takes_the_options_its_page_names() {
    let folder = Folder::new();
    let path = folder.file("a.txt", "made by hand\nin May\ngene;n\nTP53;4\n");
    for (read, options) in [
        ("read_csv", r#"{separator: ";", skip: 2}"#),
        ("read_csv", r#"{sep: ";", skip: 2.0}"#),
        ("read_tsv", r#"{separator: ";", skip: 2}"#),
        ("read_csv", r#"{separator: ";", skip: 2, stream: true}"#),
    ] {
        let code = format!(r#"let t = {read}("{path}", {options}) |> collect()"#);
        let first = run(&format!("{code}\nstr(t[0].gene) + str(t[0].n)"));
        assert_eq!(first.unwrap().to_string(), "TP534", "{read} {options}");
    }
    let error = run(&format!(r#"read_csv("{path}", {{skip: -1}})"#)).unwrap_err();
    assert!(error.contains("must not be negative"), "{error}");

    let out = folder.file("b.txt", "");
    let written = format!(r#"write_csv(table({{a: [1], b: [2]}}), "{out}", {{separator: ";"}})"#);
    run(&written).unwrap();
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "a;b\n1;2\n");
    let wrong = run(&written.replace("\";\"", "5")).unwrap_err();
    assert!(wrong.contains("separator must be Str"), "{wrong}");
}

/// One bit in the size a BAM's block states ended the program.
#[test]
fn a_bam_block_with_an_impossible_size_is_an_error() {
    let folder = Folder::new();
    let mut bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/browser_reads.bam"
    ))
    .unwrap();
    // The end marker is a block of 28 bytes; the one before it holds reads.
    let last = bytes.len() - 28 - 1;
    bytes[last] ^= 0x20;
    let path = folder.file("reads.bam", &bytes);
    for call in [
        "read_bam(PATH) |> collect()",
        "bam(PATH) |> collect()",
        "index_file(PATH)",
    ] {
        let error = run(&call.replace("PATH", &format!("\"{path}\""))).unwrap_err();
        assert!(error.contains("damaged"), "{call}: {error}");
    }
}
