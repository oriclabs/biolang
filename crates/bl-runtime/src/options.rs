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
    OPTION_KEYS
        .binary_search_by(|(name, _)| name.cmp(&builtin))
        .ok()
        .map(|i| OPTION_KEYS[i].1)
}

/// Warn about each key of the options record in `args` that `builtin` does
/// not read. The options record is the last argument, after at least one
/// other; a lone record is the data of the call, not its options.
pub fn check_call(builtin: &str, args: &[Value]) {
    if args.len() < 2 {
        return;
    }
    let Some(Value::Record(options)) = args.last() else {
        return;
    };
    let Some(keys) = accepted_keys(builtin) else {
        return;
    };
    warn_unknown(builtin, options, keys);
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
