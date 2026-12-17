//! Options records: a warning for a key no builtin reads, and an error for
//! a value outside the set an option accepts.
//!
//! A builtin that takes an options record reads the keys it knows and used
//! to ignore the rest, so `heatmap(m, {colour: "reds"})` or a misspelt
//! `{titel: "..."}` did nothing and said nothing. Every builtin call passes
//! through [`check_call`], which compares the record's keys with the keys
//! the builtin's code can read (worked out from the source by build.rs) and
//! warns once per unknown key per statement. Warnings go where the run's
//! warnings go: stderr in `bl`, the warning channel of an SDK session.

use bl_core::value::{RecordMap, Value};

include!(concat!(env!("OUT_DIR"), "/option_keys.rs"));

/// The keys `builtin` reads from an options record, if it takes one this
/// check knows about.
pub fn accepted_keys(builtin: &str) -> Option<&'static [&'static str]> {
    // In bl-bio, where the generated list takes in the options of the readers
    // dispatched beside it.
    if builtin == "distance_matrix" {
        return Some(&["model"]);
    }
    OPTION_KEYS
        .binary_search_by(|(name, _)| name.cmp(&builtin))
        .ok()
        .map(|i| OPTION_KEYS[i].1)
}

/// Builtins whose argument at this place, counted from 0, can only be an
/// options record, with an example of one. Anything else there used to be
/// dropped without a word: `distance_matrix(a, "k80")` gave p-distances. A
/// builtin that also takes something else there, such as `glm`'s family or
/// `bam`'s region, is not listed and looks at the argument itself.
pub const OPTIONS_AT: &[(usize, &str, &[&str])] = &[
    (1, "width: 640", &["render_plot"]),
    (1, "shade: true", &["mosaic_data"]),
    (
        1,
        "title: \"...\"",
        &[
            "circos",
            "circos_plot",
            "clustered_heatmap",
            "cnv_plot",
            "coverage_track",
            "density",
            "density_plot",
            "dispersion_plot",
            "ecdf_plot",
            "elbow_plot",
            "feature_plot",
            "forest_plot",
            "genome_track",
            "heatmap",
            "hic_map",
            "histogram",
            "ideogram",
            "layered_plot",
            "lollipop",
            "ma_plot",
            "manhattan",
            "mosaic_plot",
            "oncoprint",
            "pca_plot",
            "phylo_tree",
            "plot",
            "plot_grid",
            "plot_spec",
            "qq_plot",
            "rainfall",
            "roc_curve",
            "sashimi",
            "sequence_logo",
            "umap_plot",
            "upset",
            "upset_plot",
            "variable_feature_plot",
            "venn",
            "violin",
            "violin_plot",
            "volcano",
            "volcano_plot",
        ],
    ),
    (1, "width: 40", &["bar_chart", "boxplot", "quality_plot"]),
    (1, "bins: 20", &["histogram_data"]),
    (1, "coef: 1.5", &["boxplot_data"]),
    (1, "bandwidth: 0.5", &["violin_data"]),
    (1, "max_rows: 100", &["missingness_data"]),
    (1, "label: \"...\"", &["heatmap_ascii"]),
    (
        1,
        "model: \"k80\"",
        &["distance_matrix", "neighbor_joining"],
    ),
    (
        1,
        "format: \"fasta\"",
        &[
            "alignment_text",
            "alignments",
            "parse_alignment",
            "parse_alignments",
            "read_alignment",
        ],
    ),
    (
        1,
        "model: 1",
        &["mmcif_parse", "pdb_parse", "read_structure"],
    ),
    (1, "level: \"residue\"", &["solvent_accessibility"]),
    (1, "strict: true", &["plan_backend"]),
    (1, "by: \"sample\"", &["row_number"]),
    (1, "trim_m: 0.3", &["tmm_factors"]),
    (2, "gene_col: \"entrez\"", &["gene_lm_fit"]),
    (1, "rooted: true", &["to_nexus"]),
    (1, "largest_first: true", &["tree_ladderize"]),
    (1, "trend: \"mean\"", &["vst"]),
    (2, "title: \"...\"", &["dot_plot", "gsea_plot"]),
    (2, "window: 10", &["dotplot"]),
    (2, "confidence: 0.95", &["linear_fit_data"]),
    (2, "width_mm: 90", &["save_pdf", "save_plot", "save_svg"]),
    (2, "dpi: 300", &["save_png"]),
    (2, "by: \"sample\"", &["cummax", "cummin", "cumsum", "rank"]),
    (2, "k: 20", &["cca"]),
    (2, "theta: 2", &["harmony_integrate"]),
    (
        2,
        "min_pct: 0.1",
        &["find_all_markers", "sc_find_all_markers"],
    ),
    (
        2,
        "k_anchor: 5",
        &["sc_anchor_candidates", "sc_find_anchors"],
    ),
    (2, "n_neighbors: 15", &["umap"]),
    (2, "perplexity: 30", &["tsne"]),
    (2, "min_size: 15", &["gsea_multilevel"]),
    (2, "weight: 1", &["running_enrichment"]),
    (2, "rows: \"sample\"", &["model_matrix"]),
    (2, "trend: \"mean\"", &["nb_fit"]),
    (2, "threshold: 1", &["nb_test"]),
    (2, "prior: \"normal\"", &["nb_shrink"]),
    (2, "rooted: true", &["robinson_foulds"]),
    (2, "pair: \"residue\"", &["superpose"]),
    (2, "keep: true", &["tree_prune"]),
    (2, "position: 0.5", &["tree_reroot"]),
    (2, "format: \"fasta\"", &["write_alignment"]),
    (
        3,
        "by: \"sample\"",
        &["lag", "lead", "rolling_mean", "rolling_sum"],
    ),
    (2, "delete: true", &["rsync"]),
    (3, "max_tm: 65", &["primer_design"]),
    (3, "k_weight: 100", &["sc_integrate_anchors"]),
    (3, "solver: \"lanczos\"", &["sc_pca"]),
    (4, "max_iter: 100", &["nls"]),
];

/// The same option name in the other spelling: `colour_by` for `color_by`
/// and back.
fn other_spelling(key: &str) -> Option<String> {
    if key.contains("colour") {
        Some(key.replace("colour", "color"))
    } else if key.contains("color") {
        Some(key.replace("color", "colour"))
    } else {
        None
    }
}

/// Rename each option given in the spelling `builtin` does not read
/// (`colour_by` where it reads `color_by`, or the other way) to the one it
/// does, so both spellings work. Same rule as check_call for which argument
/// is the options record.
pub fn respell(builtin: &str, args: &mut [Value]) {
    if args.len() < 2 {
        return;
    }
    let Some(Value::Record(options)) = args.last() else {
        return;
    };
    if !options.keys().any(|k| k.contains("colo")) {
        return;
    }
    let Some(accepted) = accepted_keys(builtin) else {
        return;
    };
    let rename = |key: &str| -> Option<String> {
        if accepted.contains(&key) {
            return None;
        }
        let other = other_spelling(key)?;
        (accepted.contains(&other.as_str()) && !options.contains_key(&other)).then_some(other)
    };
    if !options.keys().any(|k| rename(k).is_some()) {
        return;
    }
    let renamed: RecordMap = options
        .iter()
        .map(|(k, v)| (rename(k).unwrap_or_else(|| k.clone()), v.clone()))
        .collect();
    if let Some(last) = args.last_mut() {
        *last = Value::Record(renamed.into());
    }
}

/// Refuse an options argument that is not a record, and warn about each key
/// of the options record in `args` that `builtin` does not read. For the
/// warning the options record is the last argument, after at least one
/// other; a lone record is the data of the call, not its options.
pub fn check_call(builtin: &str, args: &[Value]) -> bl_core::error::Result<()> {
    if args.len() < 2 {
        return Ok(());
    }
    let keys = accepted_keys(builtin);
    if let Some(Value::Record(options)) = args.last() {
        if let Some(keys) = keys {
            warn_unknown(builtin, options, keys);
        }
    }
    for (at, _, names) in OPTIONS_AT {
        if names.contains(&builtin) {
            require_record(builtin, args, *at)?;
        }
    }
    Ok(())
}

/// An error unless argument `at`, the options, is a record, nil or absent.
pub fn require_record(builtin: &str, args: &[Value], at: usize) -> bl_core::error::Result<()> {
    match args.get(at) {
        None | Some(Value::Nil | Value::Record(_) | Value::Map(_)) => Ok(()),
        Some(other) => {
            let example = OPTIONS_AT
                .iter()
                .find(|(_, _, names)| names.contains(&builtin))
                .map(|(_, example, _)| format!(" such as {{{example}}}"));
            Err(bl_core::error::BioLangError::type_error(
                format!(
                    "{builtin}(): options must be a Record{}, got {}",
                    example.unwrap_or_default(),
                    other.type_of()
                ),
                None,
            ))
        }
    }
}

/// Warn about each key of `options` not among `accepted`, once per key per
/// statement. For a builtin that reads its options in a way the generated
/// table cannot see, call this with the keys it does read.
pub fn warn_unknown(builtin: &str, options: &RecordMap, accepted: &[&str]) {
    for key in options.keys() {
        if accepted.contains(&key.as_str()) {
            continue;
        }
        let place = crate::builtins::current_offset()
            .map(|offset| offset.to_string())
            .unwrap_or_default();
        let mut message = format!("{builtin}(): unknown option '{key}' is ignored");
        if let Some(near) = closest(key, accepted) {
            message.push_str(&format!("; did you mean '{near}'?"));
        } else if builtin == "plot" && other_spelling(key).is_some() {
            message.push_str(
                "; plot() has no colour option: colour by a column with \
                 layered_plot(table, {x, y, color_by: \"column\"})",
            );
        }
        bl_core::warnings::warn_once_keyed(
            &format!("unknown option {builtin} {key} @{place}"),
            &message,
        );
    }
}

/// Require `value`, given for `option` of `builtin`, to be one of
/// `accepted`, with an error that lists them. For enum-like options, where a
/// value nothing matches used to fall back to a default without a word.
pub fn one_of(
    builtin: &str,
    option: &str,
    value: &str,
    accepted: &[&str],
) -> bl_core::error::Result<()> {
    if accepted.contains(&value) {
        return Ok(());
    }
    let list = accepted
        .iter()
        .map(|a| format!("\"{a}\""))
        .collect::<Vec<_>>()
        .join(", ");
    Err(bl_core::error::BioLangError::runtime(
        bl_core::error::ErrorKind::TypeError,
        format!("{builtin}(): unknown {option} \"{value}\"; use one of {list}"),
        None,
    ))
}

/// The accepted key nearest `key` by edit distance, if one is close enough
/// to be the key that was meant.
fn closest<'a>(key: &str, accepted: &[&'a str]) -> Option<&'a str> {
    let limit = if key.len() <= 4 { 1 } else { 2 };
    accepted
        .iter()
        .map(|a| (edit_distance(key, a), *a))
        .filter(|(d, _)| *d <= limit)
        .min()
        .map(|(_, a)| a)
}

fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cur = row[j + 1];
            row[j + 1] = if ca == *cb {
                prev
            } else {
                1 + prev.min(cur).min(row[j])
            };
            prev = cur;
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// colour and color name the same option, whichever the builtin reads;
    /// plot() reads neither, so it warns about both alike.
    #[test]
    fn colour_and_color_are_one_option() {
        let options = |key: &str| {
            let mut map = RecordMap::new();
            map.insert(key.to_string(), Value::Str("condition".into()));
            map.insert("x".to_string(), Value::Str("x".into()));
            vec![Value::Nil, Value::Record(map.into())]
        };
        let keys = |args: &[Value]| match args.last() {
            Some(Value::Record(map)) => map.keys().cloned().collect::<Vec<_>>(),
            _ => panic!(),
        };
        let mut args = options("colour_by");
        respell("layered_plot", &mut args);
        assert_eq!(keys(&args), ["color_by", "x"]);
        let mut args = options("color_by");
        respell("layered_plot", &mut args);
        assert_eq!(keys(&args), ["color_by", "x"]);

        let plot = accepted_keys("plot").unwrap();
        assert!(!plot.contains(&"colour") && !plot.contains(&"color"));
        let mut args = options("colour");
        respell("plot", &mut args);
        assert_eq!(keys(&args), ["colour", "x"]);
    }

    #[test]
    fn the_table_is_sorted_for_lookup() {
        assert!(OPTION_KEYS.windows(2).all(|w| w[0].0 < w[1].0));
    }

    #[test]
    fn the_plots_named_in_the_report_are_checked() {
        for name in [
            "plot",
            "histogram",
            "volcano",
            "ma_plot",
            "dispersion_plot",
            "genome_track",
            "bar_chart",
            "dotplot",
            "phylo_tree",
            "heatmap",
        ] {
            let keys = accepted_keys(name).unwrap_or_else(|| panic!("{name} is not checked"));
            assert!(!keys.is_empty(), "{name}");
        }
        assert!(accepted_keys("volcano").unwrap().contains(&"fc_threshold"));
        assert!(accepted_keys("heatmap").unwrap().contains(&"colors"));
    }

    #[test]
    fn a_near_miss_is_suggested() {
        assert_eq!(closest("titel", &["title", "width"]), Some("title"));
        assert_eq!(closest("zzzzzz", &["title", "width"]), None);
    }
}
