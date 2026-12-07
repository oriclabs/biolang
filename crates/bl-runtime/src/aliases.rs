//! Builtins that answer to two names.
//!
//! Each alias stays callable for good: scripts, the book and code people (and
//! AI assistants) write by guessing a familiar name all rely on them. The
//! canonical name is the one the docs teach, completions offer first, and an
//! alias's help points to. `tests/alias_tests.rs` checks that every pair
//! gives the same answer, so an alias cannot drift into a different function.
//!
//! Only true aliases belong here. `seq_len` is not `len` (it takes sequences
//! only), the short readers `fastq`, `vcf`, `bed`... stream where `read_fastq`
//! and friends load, and `lines` splits text where `read_lines` reads a file.

/// `(alias, canonical)` pairs.
pub const BUILTIN_ALIASES: &[(&str, &str)] = &[
    ("typeof", "type"),
    ("to_string", "str"),
    ("to_table", "table"),
    ("ncols", "ncol"),
    ("inspect", "tap"),
    ("csv", "read_csv"),
    ("tsv", "read_tsv"),
    ("stats_normal_qq_plot", "normal_qq_plot"),
];

/// The canonical name for an alias; `None` for a name that is not an alias.
pub fn canonical_name(name: &str) -> Option<&'static str> {
    BUILTIN_ALIASES
        .iter()
        .find(|(alias, _)| *alias == name)
        .map(|(_, canonical)| *canonical)
}

/// The aliases of a canonical name, in table order.
pub fn aliases_of(canonical: &str) -> Vec<&'static str> {
    BUILTIN_ALIASES
        .iter()
        .filter(|(_, target)| *target == canonical)
        .map(|(alias, _)| *alias)
        .collect()
}
