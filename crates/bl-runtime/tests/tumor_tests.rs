//! `microsatellites`, `msi_score` and `mutation_burden`. The BAM files, the
//! repeats and the p-values come from fixtures/tumor/make.py, which counts
//! for itself and asks SciPy.

use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::Interpreter;

const FILES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/tumor");

fn run(code: &str) -> Result<String, String> {
    let code = code.replace("FILES", &FILES.replace('\\', "/"));
    let tokens = Lexer::new(&code).tokenize().unwrap();
    let parsed = Parser::new(tokens).parse().unwrap();
    assert!(parsed.errors.is_empty(), "{code}: {:?}", parsed.errors);
    let result = Interpreter::new().run(&parsed.program);
    result.map(|v| v.to_string()).map_err(|e| e.to_string())
}

fn ok(code: &str) -> String {
    run(code).unwrap_or_else(|e| panic!("{code}\n{e}"))
}

fn expected(name: &str) -> Vec<Vec<String>> {
    let text = std::fs::read_to_string(format!("{FILES}/{name}")).unwrap();
    let rows = text.lines().skip(1);
    rows.map(|line| line.split('\t').map(str::to_string).collect())
        .collect()
}

/// The rows of a table as text, one line each.
fn rows(table: &str, columns: &str) -> Vec<Vec<String>> {
    let cells = columns
        .split(' ')
        .map(|column| format!("str(r.{column})"))
        .collect::<Vec<_>>()
        .join(", ");
    ok(&format!(
        "let t = {table}\nt |> map(|r| join([{cells}], \" \")) |> join(\"\\n\")"
    ))
    .lines()
    .map(|line| line.split(' ').map(str::to_string).collect())
    .collect()
}

#[test]
fn the_repeats_are_those_a_regular_expression_finds() {
    let columns = "chrom start end unit copies";
    let sites = expected("sites.tsv");
    assert_eq!(
        rows("microsatellites(\"FILES/reference.fa\")", columns),
        sites
    );
    // The same from records already read, as a table, a list or a stream.
    for records in [
        "read_fasta(\"FILES/reference.fa\")",
        "fasta(\"FILES/reference.fa\")",
        "fasta(\"FILES/reference.fa\") |> collect()",
    ] {
        assert_eq!(rows(&format!("microsatellites({records})"), columns), sites);
    }
}

#[test]
fn the_shortest_unit_names_a_repeat() {
    let find = |sequence: &str, options: &str| {
        let table = format!("microsatellites([{{id: \"s\", seq: \"{sequence}\"}}]{options})");
        rows(&table, "start end unit copies")
            .into_iter()
            .map(|row| row.join(" "))
            .collect::<Vec<_>>()
    };
    assert_eq!(find("CCATATATATATGG", ""), ["2 12 AT 5"]);
    // The unit at the end that is not whole is left out.
    assert_eq!(find("CCATATATATATAGG", ""), ["2 12 AT 5"]);
    assert_eq!(find("GAAAAAAAAAC", ""), [""; 0]);
    assert_eq!(find("GAAAAAAAAAC", ", {min_homopolymer: 9}"), ["1 10 A 9"]);
    // Nine As are no repeat of AA either.
    assert_eq!(find("GAAAAAAAAC", ", {min_repeats: 4}"), [""; 0]);
    assert_eq!(find("CATATATATG", ", {min_repeats: 4}"), ["1 9 AT 4"]);
    assert_eq!(find("AAAAANAAAAANAAAAAA", ""), [""; 0]);
    assert_eq!(
        find("AAAAAAAAAAACACACACACAC", ""),
        ["0 11 A 11", "11 21 CA 5"]
    );
    assert_eq!(find("", ""), [""; 0]);
}

#[test]
fn the_score_and_the_p_values_are_those_of_scipy() {
    let call = "msi_score(\"FILES/tumor.bam\", \"FILES/normal.bam\", \
                microsatellites(\"FILES/reference.fa\"))";
    let expected = expected("expected.tsv");
    let columns = "chrom start tumor_reads normal_reads tumor_length normal_length p_value padj";
    let found = rows(&format!("{call}.sites"), columns);
    assert_eq!(found.len(), expected.len());
    for (found, expected) in found.iter().zip(&expected) {
        assert_eq!(found[..4], expected[..4]);
        for (found, expected) in found[4..].iter().zip(&expected[4..]) {
            let (a, b): (f64, f64) = (found.parse().unwrap(), expected.parse().unwrap());
            assert!((a - b).abs() <= 1e-9 * b.abs(), "{found} {expected}");
        }
    }
    let unstable = expected
        .iter()
        .filter(|row| row[7].parse::<f64>().unwrap() < 0.05)
        .count();
    let score: f64 = ok(&format!("{call}.score")).parse().unwrap();
    assert!((score - 100.0 * unstable as f64 / expected.len() as f64).abs() < 1e-12);
    assert_eq!(ok(&format!("{call}.unstable")), unstable.to_string());
    assert_eq!(ok(&format!("{call}.tested")), expected.len().to_string());
}

/// A sample against itself has no unstable repeats.
#[test]
fn a_sample_against_itself_scores_0() {
    let call = "msi_score(\"FILES/tumor.bam\", \"FILES/tumor.bam\", \
                read_tsv(\"FILES/sites.tsv\"))";
    assert_eq!(ok(&format!("{call}.score")), "0.0");
}

#[test]
fn no_site_with_enough_reads_is_no_score() {
    let call = "msi_score(\"FILES/tumor.bam\", \"FILES/normal.bam\", \
                read_tsv(\"FILES/sites.tsv\"), {min_reads: 500})";
    assert_eq!(ok(&format!("str({call}.score)")), "nil");
    assert_eq!(ok(&format!("{call}.tested")), "0");
    let sites = ok("str(nrow(read_tsv(\"FILES/sites.tsv\")))");
    assert_eq!(ok(&format!("str({call}.too_few_reads)")), sites);
}

const MAF: &str = "let t = table({\
    Tumor_Sample_Barcode: [\"a\", \"a\", \"a\", \"a\", \"a\", \"b\", \"c\"], \
    Chromosome: [1, 1, 1, 1, 2, 1, 1], \
    Start_Position: [100, 100, 101, 200, 300, 100, 150], \
    Reference_Allele: [\"C\", \"C\", \"G\", \"A\", \"AT\", \"C\", \"C\"], \
    Tumor_Seq_Allele2: [\"T\", \"T\", \"A\", \"G\", \"-\", \"T\", \"T\"], \
    Variant_Classification: [\"Missense_Mutation\", \"Missense_Mutation\", \"Silent\", \
        \"Nonsense_Mutation\", \"Frame_Shift_Del\", \"Splice_Site\", \"Intron\"], \
    t_depth: [100, 100, 100, 20, 100, 100, 100], \
    t_alt_count: [40, 40, 40, 10, 4, 5, 40]})\n";

fn burdens(target: &str, options: &str) -> String {
    ok(&format!(
        "{MAF}mutation_burden(t, {target}{options}) \
         |> map(|r| r.sample + \":\" + str(r.mutations) + \":\" + str(r.burden)) |> join(\" \")"
    ))
}

/// The mutation listed twice counts once, and a sample without any that
/// counts is there with 0.
#[test]
fn a_burden_is_mutations_per_megabase_for_each_sample() {
    assert_eq!(burdens("2", ""), "a:3:1.5 b:1:0.5 c:0:0.0");
    assert_eq!(
        burdens("2", ", {count: \"coding\"}"),
        "a:4:2.0 b:1:0.5 c:0:0.0"
    );
    assert_eq!(
        burdens("2", ", {count: \"all\"}"),
        "a:4:2.0 b:1:0.5 c:1:0.5"
    );
}

/// Every variant of a sample is counted once, as a mutation or under the
/// reason that it is not one.
#[test]
fn a_burden_says_what_was_left_out() {
    let columns =
        "variants mutations outside_target below_limits other_effect effect_unknown repeated";
    let list = columns.split(' ').map(|name| format!("r.{name}"));
    let code = |options: &str| {
        format!(
            "{MAF}let t = mutate(t, \"Variant_Classification\", |r| \
             if r.Start_Position == 200 {{ \"\" }} else {{ r.Variant_Classification }})\n\
             mutation_burden(t, table({{chrom: [1], start: [0], end: [250]}}){options}) \
             |> map(|r| [{}] |> map(|n| str(n)) |> join(\" \")) |> join(\", \")",
            list.clone().collect::<Vec<_>>().join(", ")
        )
    };
    assert_eq!(ok(&code("")), "5 1 1 0 1 1 1, 1 1 0 0 0 0 0, 1 0 0 0 1 0 0");
    assert_eq!(
        ok(&code(", {min_alt: 6, count: \"all\"}")),
        "5 3 1 0 0 0 1, 1 0 0 1 0 0 0, 1 1 0 0 0 0 0"
    );
}

/// Another change at the same place is another mutation.
#[test]
fn two_changes_at_one_place_count_as_two() {
    let table = "table({Tumor_Sample_Barcode: [\"a\", \"a\", \"a\"], Chromosome: [1, 1, 1], \
                 Start_Position: [5, 5, 5], Reference_Allele: [\"C\", \"C\", \"C\"], \
                 Tumor_Seq_Allele2: [\"T\", \"G\", \"T\"]})";
    let code = format!("mutation_burden({table}, 1, {{count: \"all\"}})[0].mutations");
    assert_eq!(ok(&code), "2");
}

/// The limits of the harmonisation project: 25 reads, 3 of them with the
/// mutation, and 5 in 100.
#[test]
fn limits_leave_out_unsure_mutations() {
    assert_eq!(burdens("1", ", {min_depth: 25}"), "a:2:2.0 b:1:1.0 c:0:0.0");
    assert_eq!(burdens("1", ", {min_alt: 5}"), "a:2:2.0 b:1:1.0 c:0:0.0");
    assert_eq!(burdens("1", ", {min_vaf: 0.05}"), "a:2:2.0 b:1:1.0 c:0:0.0");
    // 5 is meant as 5 percent, and left out every mutation.
    let percent = run(&format!("{MAF}mutation_burden(t, 1, {{min_vaf: 5}})"));
    assert!(percent.unwrap_err().contains("between 0 and 1"));
}

/// One read with the mutation of none at all is not a share of 5 in 100, and a
/// column of percentages would let everything through.
#[test]
fn a_share_that_is_not_one_does_not_pass() {
    let table = |columns: &str| {
        format!(
            "let t = table({{chrom: [\"1\", \"1\"], pos: [10, 20], ref: [\"A\", \"C\"], alt: [\"G\", \"T\"], \
             Variant_Classification: [\"Missense_Mutation\", \"Missense_Mutation\"], {columns}}})\n\
             let b = mutation_burden(t, 1, {{min_vaf: 0.05}})[0]\nstr([b.mutations, b.below_limits])\n"
        )
    };
    assert_eq!(
        ok(&table("t_depth: [0, 100], t_alt_count: [1, 20]")),
        "[1, 1]"
    );
    assert_eq!(ok(&table("vaf: [0.01, 1.0]")), "[1, 1]");
    let percent = run(&table("vaf: [12.5, 40]")).unwrap_err();
    assert!(percent.contains("percentages"), "{percent}");
    for wrong in [
        "vaf: [-0.5, 1.0]",
        "t_depth: [10, 100], t_alt_count: [20, 20]",
        "t_depth: [-10, 100], t_alt_count: [-2, 20]",
    ] {
        let error = run(&table(wrong)).expect_err(wrong);
        assert!(error.contains("row 1 has"), "{wrong}: {error}");
    }
}

/// Regions that overlap count once, and what lies outside them does not.
/// Positions count from 1 and BED starts from 0.
#[test]
fn a_target_can_be_a_table_of_regions() {
    let bed = "table({chrom: [1, 1, 1], start: [99, 150, 50], end: [160, 199, 120]})";
    // 50 to 199 is 149 bases: the one at 200 is the first outside.
    let per = |n: f64| n / (149.0 / 1e6);
    assert_eq!(
        burdens(bed, ""),
        format!("a:1:{} b:1:{} c:0:0.0", per(1.0), per(1.0))
    );
    let edge = "table({chrom: [1], start: [199], end: [200]})";
    assert!(burdens(edge, "").starts_with("a:1:"));
    let after = "table({chrom: [1], start: [200], end: [300]})";
    assert!(burdens(after, "").starts_with("a:0:"));
    // The same region as GFF has it.
    let gff = "table({seqid: [1], start: [200], end: [200]})";
    assert!(burdens(gff, "").starts_with("a:1:"));
}

#[test]
fn a_vcf_is_one_sample() {
    let vcf = "let t = table({chrom: [\"1\", \"1\"], pos: [10, 20], ref: [\"C\", \"G\"], \
               alt: [\"T\", \"A\"]})\n";
    let code = format!("{vcf}str(mutation_burden(t, 4, {{count: \"all\"}})[0].burden)");
    assert_eq!(ok(&code), "0.5");
    let error = run(&format!("{vcf}mutation_burden(t, 4)")).unwrap_err();
    assert!(error.contains("count: \"all\""), "{error}");
    let effects = "let t = mutate(t, \"consequence\", |r| \
                   \"splice_region_variant&synonymous_variant\")\n";
    let code =
        format!("{vcf}{effects}str(mutation_burden(t, 4, {{count: \"coding\"}})[0].mutations)");
    assert_eq!(ok(&code), "2");
    let code = format!("{vcf}{effects}str(mutation_burden(t, 4)[0].mutations)");
    assert_eq!(ok(&code), "0");
}

#[test]
fn what_cannot_be_used_is_an_error() {
    let score = "msi_score(\"FILES/tumor.bam\", \"FILES/normal.bam\", ";
    for (code, says) in [
        (format!("{MAF}mutation_burden(t, 0)"), "megabases"),
        (format!("{MAF}mutation_burden(t, 32102000)"), "megabases"),
        (
            format!("{MAF}mutation_burden(t, 2, {{min_dp: 3}})"),
            "min_dp",
        ),
        (
            format!("{MAF}mutation_burden(t, 2, {{count: \"most\"}})"),
            "coding",
        ),
        ("mutation_burden(table({a: [1]}), 2)".to_string(), "chrom"),
        ("microsatellites(5)".to_string(), "FASTA"),
        ("microsatellites([], {max_unit: 0})".to_string(), "max_unit"),
        (format!("{score}table({{a: [1]}}))"), "chrom"),
        (
            format!("{score}read_tsv(\"FILES/sites.tsv\"), {{fdr: 5}})"),
            "fdr",
        ),
        (
            "msi_score(\"FILES/none.bam\", \"FILES/none.bam\", read_tsv(\"FILES/sites.tsv\"))"
                .to_string(),
            "not found",
        ),
    ] {
        let error = run(&code).unwrap_err();
        assert!(error.contains(says), "{code}: {error}");
    }
}
