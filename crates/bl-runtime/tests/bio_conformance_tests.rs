//! Format and genomic-interval conformance tests derived from official
//! specifications (`hts-specs` / `htslib` for VCF/SAM/BAM, `bedtools` for BED
//! and interval algebra, Sequence Ontology GFF3, and adversarial FASTA/FASTQ).
//!
//! Every check runs real BioLang scripts through the interpreter (`Lexer` ->
//! `Parser` -> `Interpreter`), proving both parser compliance and that the DSL
//! can express standard genomics operations over messy real-world inputs.

use std::io::Write;
use std::path::Path;

use bl_core::value::Value;
use flate2::write::GzEncoder;
use flate2::Compression;

fn eval(code: &str) -> Result<Value, String> {
    let tokens = bl_lexer::Lexer::new(code)
        .tokenize()
        .map_err(|e| e.format_with_source(code))?;
    let parsed = bl_parser::Parser::new(tokens)
        .parse()
        .map_err(|e| e.format_with_source(code))?;
    if parsed.has_errors() {
        return Err(parsed
            .errors
            .iter()
            .map(|e| e.format_with_source(code))
            .collect::<Vec<_>>()
            .join("\n"));
    }
    bl_runtime::Interpreter::new()
        .run(&parsed.program)
        .map_err(|e| e.format_with_source(code))
}

fn bl_path(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

/// Write a multi-member gzip file (like BGZF, where multiple independent gzip
/// streams are concatenated). A single-member decoder stops after member 1.
fn write_multi_member_gz(path: &Path, chunks: &[&str]) {
    let mut bytes = Vec::new();
    for chunk in chunks {
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(chunk.as_bytes()).unwrap();
        bytes.extend(enc.finish().unwrap());
    }
    std::fs::write(path, bytes).unwrap();
}

/// Wrap raw bytes in a spec-compliant BGZF block (hts-specs SAMv1 §4.1)
/// followed by the 28-byte BGZF EOF marker.
fn encode_bgzf_block(raw: &[u8]) -> Vec<u8> {
    let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), Compression::default());
    enc.write_all(raw).unwrap();
    let cdata = enc.finish().unwrap();

    // BGZF block total size = 18 (header) + cdata.len() + 8 (trailer); BSIZE = total - 1
    let bsize = (18 + cdata.len() + 8 - 1) as u16;
    let mut out = Vec::with_capacity(18 + cdata.len() + 8 + 28);
    // Standard 18-byte BGZF header with BC subfield (XLEN = 6, SI1='B', SI2='C', SLEN=2, BSIZE)
    out.extend_from_slice(&[
        0x1f, 0x8b, // ID1, ID2
        0x08, // CM = deflate
        0x04, // FLG = FEXTRA
        0x00, 0x00, 0x00, 0x00, // MTIME
        0x00, // XFL
        0xff, // OS = unknown
        0x06, 0x00, // XLEN = 6
        b'B', b'C', // SI1, SI2
        0x02, 0x00, // SLEN = 2
    ]);
    out.extend_from_slice(&bsize.to_le_bytes());
    out.extend_from_slice(&cdata);
    let crc = crc32fast::hash(raw);
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&(raw.len() as u32).to_le_bytes());

    // Standard empty BGZF EOF marker (hts-specs SAMv1 §4.1.2)
    let bgzf_eof: [u8; 28] = [
        0x1f, 0x8b, 0x08, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0x06, 0x00, 0x42, 0x43, 0x02,
        0x00, 0x1b, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];
    out.extend_from_slice(&bgzf_eof);
    out
}

/// Build a spec-compliant BGZF-compressed BAM v1 file from raw BAM payload bytes.
fn write_bgzf_bam(path: &Path, sam_header: &str, refs: &[(&str, u32)], records: &[Vec<u8>]) {
    let mut raw = Vec::new();
    // BAM magic
    raw.extend_from_slice(b"BAM\x01");
    // SAM header text
    raw.extend_from_slice(&(sam_header.len() as u32).to_le_bytes());
    raw.extend_from_slice(sam_header.as_bytes());
    // Reference dictionary
    raw.extend_from_slice(&(refs.len() as u32).to_le_bytes());
    for (name, len) in refs {
        raw.extend_from_slice(&((name.len() + 1) as u32).to_le_bytes());
        raw.extend_from_slice(name.as_bytes());
        raw.push(0); // NUL terminator
        raw.extend_from_slice(&len.to_le_bytes());
    }
    // Alignment records
    for rec in records {
        raw.extend_from_slice(&(rec.len() as u32).to_le_bytes());
        raw.extend_from_slice(rec);
    }

    std::fs::write(path, encode_bgzf_block(&raw)).unwrap();
}

/// Encode a single BAM v1 alignment record body (without the leading block_size).
fn encode_bam_record(
    ref_id: i32,
    pos_0based: i32,
    mapq: u8,
    flag: u16,
    next_ref_id: i32,
    next_pos_0based: i32,
    tlen: i32,
    qname: &str,
    cigar_ops: &[(u32, u32)], // (len, op_code: M=0,I=1,D=2,N=3,S=4,H=5,P=6,==7,X=8)
    seq: &str,
    qual_phred: &[u8],
) -> Vec<u8> {
    let l_read_name = (qname.len() + 1) as u8;
    let n_cigar_op = cigar_ops.len() as u16;
    let l_seq = seq.len() as u32;
    let bin: u16 = 4680; // reg2bin(0, 1)
    let bin_mq_nl: u32 = ((bin as u32) << 16) | ((mapq as u32) << 8) | (l_read_name as u32);
    let flag_nc: u32 = ((flag as u32) << 16) | (n_cigar_op as u32);

    let mut rec = Vec::new();
    rec.extend_from_slice(&ref_id.to_le_bytes());
    rec.extend_from_slice(&pos_0based.to_le_bytes());
    rec.extend_from_slice(&bin_mq_nl.to_le_bytes());
    rec.extend_from_slice(&flag_nc.to_le_bytes());
    rec.extend_from_slice(&l_seq.to_le_bytes());
    rec.extend_from_slice(&next_ref_id.to_le_bytes());
    rec.extend_from_slice(&next_pos_0based.to_le_bytes());
    rec.extend_from_slice(&tlen.to_le_bytes());
    rec.extend_from_slice(qname.as_bytes());
    rec.push(0);
    for &(len, op) in cigar_ops {
        rec.extend_from_slice(&((len << 4) | op).to_le_bytes());
    }
    // 4-bit BAM base encoding: =ACMGRSVTWYHKDBN -> 0..15
    let encode_base = |b: u8| -> u8 {
        match b.to_ascii_uppercase() {
            b'=' => 0,
            b'A' => 1,
            b'C' => 2,
            b'M' => 3,
            b'G' => 4,
            b'R' => 5,
            b'S' => 6,
            b'V' => 7,
            b'T' => 8,
            b'W' => 9,
            b'Y' => 10,
            b'H' => 11,
            b'K' => 12,
            b'D' => 13,
            b'B' => 14,
            _ => 15, // N
        }
    };
    let seq_bytes = seq.as_bytes();
    for pair in seq_bytes.chunks(2) {
        let hi = encode_base(pair[0]);
        let lo = if pair.len() == 2 {
            encode_base(pair[1])
        } else {
            0
        };
        rec.push((hi << 4) | lo);
    }
    rec.extend_from_slice(qual_phred);
    rec
}

// ── 1. BED & Genomic Intervals (bedtools spec conformance) ───────────────────

#[test]
fn bedtools_half_open_bookended_and_multichrom_intervals() {
    let dir = tempfile::tempdir().unwrap();
    let a_path = dir.path().join("a.bed");
    let b_path = dir.path().join("b.bed");

    // Track/browser headers, comments, unsorted intervals, bookended [10,20) & [20,30),
    // nested [100,200) & [120,150), and chr2 isolation.
    std::fs::write(
        &a_path,
        "track name=a description=\"bedtools edge cases\"\n\
         browser position chr1:1-500\n\
         # comment line\n\
         chr1\t100\t200\tnested_outer\t500\t+\n\
         chr1\t10\t20\tleft\t100\t+\n\
         chr1\t120\t150\tnested_inner\t200\t-\n\
         chr2\t10\t20\tother_chr\t300\t+\n",
    )
    .unwrap();
    std::fs::write(
        &b_path,
        "chr1\t20\t30\tbookended_no_overlap\n\
         chr1\t19\t30\tone_bp_overlap\n\
         chr1\t130\t140\thits_both_nested\n\
         chr2\t20\t40\tchr2_bookended\n",
    )
    .unwrap();

    let script = format!(
        r#"
let a = read_bed("{a}")
let b = read_bed("{b}")
let t = interval_tree(a)

# 0-based half-open [10,20) vs [20,30): bookended intervals MUST NOT overlap
let bookended = count_overlaps(t, "chr1", 20, 30)
# [10,20) vs [19,30): 1 bp overlap at base 19
let one_bp = count_overlaps(t, "chr1", 19, 30)
# [130,140) overlaps both [100,200) and [120,150)
let nested = count_overlaps(t, "chr1", 130, 140)
# chr1 query must not hit chr2:10-20; chr2 [20,40) is bookended with chr2 [10,20)
let chr2_bookended = count_overlaps(t, "chr2", 20, 40)
let chr3_missing = count_overlaps(t, "chr3", 0, 1000)
# Total overlaps across query table b: 0 + 1 + 2 + 0 = 3
let bulk = bulk_overlaps(t, b)

[len(a), bookended, one_bp, nested, chr2_bookended, chr3_missing, bulk]
"#,
        a = bl_path(&a_path),
        b = bl_path(&b_path)
    );

    let Value::List(out) = eval(&script).unwrap() else {
        panic!()
    };
    let ints: Vec<i64> = out.iter().map(|v| v.as_int().unwrap()).collect();
    assert_eq!(ints, vec![4, 0, 1, 2, 0, 0, 3]);
}

#[test]
fn bedtools_gzipped_bed_and_dsl_merge_coverage() {
    let dir = tempfile::tempdir().unwrap();
    let gz_path = dir.path().join("regions.bed.gz");
    // Multi-member gzip BED with unsorted, overlapping, and bookended regions.
    write_multi_member_gz(
        &gz_path,
        &[
            "track name=part1\nchr1\t20\t30\nchr1\t10\t20\n",
            "chr1\t15\t25\nchr1\t50\t60\nchr2\t5\t15\n",
        ],
    );

    // Pure BioLang bedtools-merge algorithm (merges overlapping AND bookended
    // intervals: next.start <= cur.end) and computes exact non-redundant bp.
    let script = format!(
        r#"
let tbl = read_bed("{path}")
let by_chr = tbl |> group_by("chrom")
let merged_bp = keys(by_chr) |> map(|c| {{
    let sorted = by_chr[c] |> arrange("start")
    let starts = col(sorted, "start")
    let ends = col(sorted, "end")
    let cur_s = starts[0]
    let cur_e = ends[0]
    let total = 0
    for i in 1..len(starts) {{
        if starts[i] <= cur_e {{
            if ends[i] > cur_e {{ cur_e = ends[i] }}
        }} else {{
            total = total + (cur_e - cur_s)
            cur_s = starts[i]
            cur_e = ends[i]
        }}
    }}
    total + (cur_e - cur_s)
}}) |> sum()
[len(tbl), merged_bp]
"#,
        path = bl_path(&gz_path)
    );

    let Value::List(out) = eval(&script).unwrap_or_else(|e| panic!("{e}")) else {
        panic!();
    };
    // chr1: [10,20) U [15,25) U [20,30) = [10,30) (20 bp) + [50,60) (10 bp) = 30 bp
    // chr2: [5,15) (10 bp) -> total 40 bp across 5 input rows
    assert_eq!(out[0].as_int(), Some(5));
    assert_eq!(out[1].as_int(), Some(40));
}

#[test]
fn bedtools_strand_aware_extend_flank_and_coord_systems() {
    let script = r#"
let plus = {chrom: "chr1", start: 100, end: 200, strand: "+"}
let minus = {chrom: "chr1", start: 100, end: 200, strand: "-"}
let near0 = {chrom: "chr1", start: 5, end: 20, strand: "+"}

# extend_interval(rec, upstream, downstream):
# + strand: [100-50, 200+10] = [50, 210]
# - strand: 5' is end, so [100-10, 200+50] = [90, 250]
# clamp start at 0: [max(0, 5-20), 20+5] = [0, 25]
let ep = extend_interval(plus, 50, 10)
let em = extend_interval(minus, 50, 10)
let e0 = extend_interval(near0, 20, 5)

# flank(rec, size, side): 5' on + is [50,100), 5' on - is [200,250)
let fp5 = flank(plus, 50, "5'")
let fm5 = flank(minus, 50, "5'")
let fm3 = flank(minus, 50, "3'")

# Coordinate conversion: BED 0-based half-open [100, 200) <-> GFF 1-based closed [101, 200]
let b = coord_bed({chrom: "chr1", start: 100, end: 200})
let g = coord_convert(b, "gff")
let back = coord_convert(g, "bed")
let compat_same = coord_check(b, back)
let compat_diff = coord_check(b, g)

[
    ep.start, ep.end,
    em.start, em.end,
    e0.start, e0.end,
    fp5.start, fp5.end,
    fm5.start, fm5.end,
    fm3.start, fm3.end,
    g.start, g.end,
    back.start, back.end,
    compat_same, compat_diff
]
"#;
    let Value::List(out) = eval(script).unwrap_or_else(|e| panic!("{e}")) else {
        panic!();
    };
    let expected_ints = [
        50, 210, 90, 250, 0, 25, 50, 100, 200, 250, 50, 100, 101, 200, 100, 200,
    ];
    for (i, &exp) in expected_ints.iter().enumerate() {
        assert_eq!(out[i].as_int(), Some(exp), "index {i}: got {:?}", out[i]);
    }
    assert_eq!(out[16], Value::Bool(true));
    assert_eq!(out[17], Value::Bool(false));
}

#[test]
fn bed_validator_rejects_malformed_lines() {
    let dir = tempfile::tempdir().unwrap();
    let bad = dir.path().join("bad.bed");
    std::fs::write(&bad, "chr1\t10\t20\nchr1\tnot_an_int\t30\nchr1\t50\n").unwrap();

    let script = format!(
        r#"let r = validate("{}")
[r.valid, len(r.errors)]"#,
        bl_path(&bad)
    );
    let Value::List(out) = eval(&script).unwrap() else {
        panic!()
    };
    assert_eq!(out[0], Value::Bool(false));
    assert_eq!(out[1].as_int(), Some(2));
}

// ── 2. VCF 4.2/4.3 Conformance (hts-specs) ───────────────────────────────────

#[test]
fn hts_vcf_multiallelic_info_missing_values_and_gzip() {
    let dir = tempfile::tempdir().unwrap();
    let vcf_gz = dir.path().join("variants.vcf.gz");
    // Multi-member gzipped VCF with quoted `=` in header Description, missing `.`
    // in ID/QUAL/FILTER/INFO, bare flags (DB, SOMATIC), multi-value AF, and
    // multi-allelic SNPs + indels.
    write_multi_member_gz(
        &vcf_gz,
        &[
            "##fileformat=VCFv4.2\n\
             ##INFO=<ID=DP,Number=1,Type=Integer,Description=\"Total Depth; x=y\">\n\
             ##INFO=<ID=AF,Number=A,Type=Float,Description=\"Allele Frequency\">\n\
             ##INFO=<ID=DB,Number=0,Type=Flag,Description=\"dbSNP membership\">\n\
             #CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tS1\n\
             chr1\t100\trs1\tA\tG\t50.5\tPASS\tDP=42;AF=0.35;DB\tGT:DP\t0/1:42\n\
             chr1\t200\t.\tC\tT,G\t.\tPASS\tDP=18;AF=0.25,0.10\tGT:DP\t1/2:18\n",
            "chr1\t300\trs3\tAT\tA\t99\tLowQual\t.\tGT\t0/1\n\
             chr2\t400\t.\tG\tA\t60\tPASS\tDP=55;SOMATIC\tGT\t0/1\n",
        ],
    );

    let script = format!(
        r#"
let vs = read_vcf("{path}")
let v0 = vs[0]
let v1 = vs[1]
let v2 = vs[2]
let v3 = vs[3]

# Transition/Transversion check over biallelic PASS SNPs:
# v0: A>G (Ti), v3: G>A (Ti) -> 2 Ti, 0 Tv
let pass_snps = vs |> filter(|v| v.filter == "PASS" and len(v.ref) == 1 and len(v.alt) == 1)
let is_ti = |v| (v.ref == "A" and v.alt == "G") or (v.ref == "G" and v.alt == "A") or (v.ref == "C" and v.alt == "T") or (v.ref == "T" and v.alt == "C")
let ti = pass_snps |> filter(is_ti) |> len()

[
    len(vs),
    v0.chrom, v0.pos, v0.id, v0.ref, v0.alt, v0.qual, v0.filter,
    v0.info.DP, v0.info.AF, v0.info.DB,
    v1.id, v1.alt, v1.qual, len(v1.info.AF), v1.info.AF[0], v1.info.AF[1],
    len(keys(v2.info)),
    v3.info.SOMATIC,
    len(pass_snps), ti
]
"#,
        path = bl_path(&vcf_gz)
    );

    let Value::List(out) = eval(&script).unwrap_or_else(|e| panic!("{e}")) else {
        panic!();
    };
    assert_eq!(out[0].as_int(), Some(4));
    assert_eq!(out[1], Value::Str("chr1".into()));
    assert_eq!(out[2].as_int(), Some(100));
    assert_eq!(out[3], Value::Str("rs1".into()));
    assert_eq!(out[4], Value::Str("A".into()));
    assert_eq!(out[5], Value::Str("G".into()));
    assert_eq!(out[6], Value::Float(50.5));
    assert_eq!(out[7], Value::Str("PASS".into()));
    assert_eq!(out[8].as_int(), Some(42));
    assert_eq!(out[9], Value::Float(0.35));
    assert_eq!(out[10], Value::Bool(true));
    assert_eq!(out[11], Value::Str(".".into()));
    assert_eq!(out[12], Value::Str("T,G".into()));
    assert_eq!(out[13], Value::Nil); // QUAL "." is missing, not 0
    assert_eq!(out[14].as_int(), Some(2));
    assert_eq!(out[15], Value::Float(0.25));
    assert_eq!(out[16], Value::Float(0.10));
    assert_eq!(out[17].as_int(), Some(0)); // "." INFO -> empty record
    assert_eq!(out[18], Value::Bool(true));
    assert_eq!(out[19].as_int(), Some(2));
    assert_eq!(out[20].as_int(), Some(2));
}

#[test]
fn hts_vcf_validator_catches_missing_header_and_bad_pos() {
    let dir = tempfile::tempdir().unwrap();
    let bad = dir.path().join("bad.vcf");
    std::fs::write(
        &bad,
        "##fileformat=VCFv4.2\nchr1\tabc\t.\tA\tG\t30\tPASS\t.\n",
    )
    .unwrap();

    let script = format!(
        r#"let r = validate("{}")
[r.valid, len(r.errors)]"#,
        bl_path(&bad)
    );
    let Value::List(out) = eval(&script).unwrap() else {
        panic!()
    };
    assert_eq!(out[0], Value::Bool(false));
    // Missing #CHROM header + non-integer POS
    assert!(out[1].as_int().unwrap() >= 2);
}

// ── 3. SAM / BAM Conformance (hts-specs / htslib) ────────────────────────────

#[test]
fn hts_sam_and_bam_binary_parity_all_cigar_ops_and_unmapped() {
    let dir = tempfile::tempdir().unwrap();
    let sam_path = dir.path().join("reads.sam");
    let bam_path = dir.path().join("reads.bam");

    let header = "@HD\tVN:1.6\tSO:coordinate\n@SQ\tSN:chr1\tLN:10000\n@RG\tID:rg1\tSM:sample1\n";
    let sam = format!(
        "{header}\
         r_cigar\t99\tchr1\t101\t60\t2=1X1I1D2S\t=\t201\t105\tACGTAC\tIIIIII\tNM:i:2\tRG:Z:rg1\n\
         r_unmapped\t4\t*\t0\t0\t*\t*\t0\t0\tACGT\t!5?I\n"
    );
    std::fs::write(&sam_path, &sam).unwrap();

    // Build identical reads as a real BGZF-compressed binary BAM v1 file.
    // Cigar ops: 2= (7), 1X (8), 1I (1), 1D (2), 2S (4); seq len = 2+1+1+2 = 6.
    let rec1 = encode_bam_record(
        0,
        100, // 0-based -> pos 101 in SAM
        60,
        99,
        0,
        200, // 0-based -> pnext 201
        105,
        "r_cigar",
        &[(2, 7), (1, 8), (1, 1), (1, 2), (2, 4)],
        "ACGTAC",
        &[40, 40, 40, 40, 40, 40], // 'I' = 33 + 40
    );
    let rec2 = encode_bam_record(
        -1,
        -1, // unmapped -> pos 0 in SAM
        0,
        4,
        -1,
        -1,
        0,
        "r_unmapped",
        &[],
        "ACGT",
        &[0, 20, 30, 40], // "!5?I"
    );
    write_bgzf_bam(&bam_path, header, &[("chr1", 10000)], &[rec1, rec2]);

    let script = format!(
        r#"
let s = read_sam("{sam}")
let b = read_bam("{bam}")
let h = sam_header("{sam}")
let bv = validate("{bam}")

# Reference consumption from CIGAR (M, D, N, =, X consume reference; I, S, H, P do not)
# For 2=1X1I1D2S: 2 + 1 + 1 = 4 bp consumed on reference.
let ref_len = |cigar| {{
    if cigar == "*" {{ 0 }} else {{
        let total = 0
        let num = 0
        for ch in split(cigar, "") {{
            if ch >= "0" and ch <= "9" {{
                num = num * 10 + int(ch)
            }} else {{
                if ch == "M" or ch == "D" or ch == "N" or ch == "=" or ch == "X" {{
                    total = total + num
                }}
                num = 0
            }}
        }}
        total
    }}
}}

let s_qnames = col(s, "qname")
let b_qnames = col(b, "qname")
let s_cigars = col(s, "cigar")
let b_cigars = col(b, "cigar")
let s_pos = col(s, "pos")
let b_pos = col(b, "pos")
let s_flags = col(s, "flag")
let b_flags = col(b, "flag")
let s_quals = col(s, "qual")
let b_quals = col(b, "qual")

[
    len(h),
    bv.valid,
    s_qnames == b_qnames,
    s_cigars == b_cigars,
    s_pos == b_pos,
    s_flags == b_flags,
    s_quals == b_quals,
    b_cigars[0],
    b_pos[0],
    b_pos[1],
    ref_len(b_cigars[0]),
    ref_len(b_cigars[1])
]
"#,
        sam = bl_path(&sam_path),
        bam = bl_path(&bam_path),
    );

    let Value::List(out) = eval(&script).unwrap_or_else(|e| panic!("{e}")) else {
        panic!();
    };
    assert_eq!(out[0].as_int(), Some(3)); // @HD, @SQ, @RG
    assert_eq!(
        out[1],
        Value::Bool(true),
        "validate(bam) must accept real BGZF BAM"
    );
    assert_eq!(out[2], Value::Bool(true), "SAM/BAM qname parity");
    assert_eq!(out[3], Value::Bool(true), "SAM/BAM cigar parity");
    assert_eq!(out[4], Value::Bool(true), "SAM/BAM pos parity");
    assert_eq!(out[5], Value::Bool(true), "SAM/BAM flag parity");
    assert_eq!(out[6], Value::Bool(true), "SAM/BAM qual parity");
    assert_eq!(out[7], Value::Str("2=1X1I1D2S".into()));
    assert_eq!(out[8].as_int(), Some(101));
    assert_eq!(out[9].as_int(), Some(0));
    assert_eq!(out[10].as_int(), Some(4));
    assert_eq!(out[11].as_int(), Some(0));
}

// ── 4. GFF3 / GTF Conformance (Sequence Ontology GFF3 spec) ──────────────────

#[test]
fn gff3_stops_at_embedded_fasta_and_reads_gzip() {
    let dir = tempfile::tempdir().unwrap();
    let gff_gz = dir.path().join("genes.gff3.gz");

    // Spec rule: `##FASTA` terminates feature records; everything after is FASTA
    // (even a synthetic tab-containing line in the FASTA block must NOT become a row).
    write_multi_member_gz(
        &gff_gz,
        &[
            "##gff-version 3\n\
             ##sequence-region chr1 1 1000\n\
             chr1\tRefSeq\tgene\t101\t500\t.\t+\t.\tID=gene1;Name=TP53\n\
             chr1\tRefSeq\texon\t101\t200\t99.5\t+\t0\tID=exon1;Parent=gene1\n\
             ###\n",
            "##FASTA\n\
             >chr1\tsrc\tgene\t1\t9\t.\t+\t.\tID=fake_in_fasta\n\
             ATGCGATCGATCG\n\
             not_a_feature\ta\tb\t1\t2\t.\t+\t.\tID=still_fasta\n",
        ],
    );

    let script = format!(
        r#"
let g = read_gff("{path}")
let types = col(g, "type")
let starts = col(g, "start")
let scores = col(g, "score")
[len(g), types[0], types[1], starts[0], scores[0] == nil, scores[1]]
"#,
        path = bl_path(&gff_gz)
    );

    let Value::List(out) = eval(&script).unwrap_or_else(|e| panic!("{e}")) else {
        panic!();
    };
    assert_eq!(
        out[0].as_int(),
        Some(2),
        "must stop parsing features at ##FASTA"
    );
    assert_eq!(out[1], Value::Str("gene".into()));
    assert_eq!(out[2], Value::Str("exon".into()));
    assert_eq!(out[3].as_int(), Some(101));
    assert_eq!(out[4], Value::Bool(true)); // "." score -> nil
    assert_eq!(out[5], Value::Float(99.5));
}

// ── 5. FASTA / FASTQ Adversarial Conformance ─────────────────────────────────

#[test]
fn fasta_and_fastq_adversarial_iupac_qual_at_plus_and_multimember_gz() {
    let dir = tempfile::tempdir().unwrap();
    let fa_gz = dir.path().join("iupac.fa.gz");
    let fq_gz = dir.path().join("tricky.fq.gz");

    // Multi-line wrapped FASTA with IUPAC ambiguity bases + CRLF + multi-member gz.
    write_multi_member_gz(
        &fa_gz,
        &[
            ">seq1 human contig\r\nACGT\r\nRYMK\r\n",
            ">seq2 second\nGGCC\n",
        ],
    );

    // Classic FASTQ trap: quality line starts with '@' (Phred 31) and '+' (Phred 10)!
    // Record 1 qual: "@+!I" -> Phred [31, 10, 0, 40] -> mean = 81/4 = 20.25
    // Record 2 qual: "5?I!" -> Phred [20, 30, 40, 0] -> mean = 90/4 = 22.5
    write_multi_member_gz(
        &fq_gz,
        &[
            "@r1 lane=1\nACGT\n+r1\n@+!I\n",
            "@r2 lane=2\nTGCA\n+\n5?I!\n",
        ],
    );

    let script = format!(
        r#"
let fa = read_fasta("{fa}") |> collect()
let fq = read_fastq("{fq}") |> collect()
[
    len(fa), fa[0].id, fa[0].length, str(fa[0].seq), fa[1].id,
    len(fq), fq[0].id, fq[0].quality, mean_phred(fq[0].quality),
    fq[1].id, fq[1].quality, mean_phred(fq[1].quality)
]
"#,
        fa = bl_path(&fa_gz),
        fq = bl_path(&fq_gz),
    );

    let Value::List(out) = eval(&script).unwrap_or_else(|e| panic!("{e}")) else {
        panic!();
    };
    assert_eq!(out[0].as_int(), Some(2));
    assert_eq!(out[1], Value::Str("seq1".into()));
    assert_eq!(out[2].as_int(), Some(8));
    assert_eq!(out[3], Value::Str("ACGTRYMK".into()));
    assert_eq!(out[4], Value::Str("seq2".into()));
    assert_eq!(out[5].as_int(), Some(2));
    assert_eq!(out[6], Value::Str("r1".into()));
    assert_eq!(out[7], Value::Str("@+!I".into()));
    assert_eq!(out[8], Value::Float(20.25));
    assert_eq!(out[9], Value::Str("r2".into()));
    assert_eq!(out[10], Value::Str("5?I!".into()));
    assert_eq!(out[11], Value::Float(22.5));
}
