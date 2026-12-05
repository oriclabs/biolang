//! The ways the same sequence gets two names: `chr1` against `1` (UCSC against
//! Ensembl), and the mitochondrion, which is `chrM` in one and `MT` in the
//! other.

use std::collections::BTreeSet;

/// A name with its prefix removed, and nothing else changed.
fn without_prefix(name: &str) -> &str {
    name.strip_prefix("chr").unwrap_or(name)
}

/// The form two spellings of one sequence share.
fn canonical(name: &str) -> &str {
    match without_prefix(name) {
        "M" | "MT" => "MT",
        bare => bare,
    }
}

/// Other names the same sequence goes by, most likely first.
pub fn other_spellings(name: &str) -> Vec<String> {
    let bare = without_prefix(name);
    let mut names = vec![bare.to_string(), format!("chr{bare}")];
    if canonical(name) == "MT" {
        for alias in ["MT", "chrM", "M", "chrMT"] {
            names.push(alias.to_string());
        }
    }
    let mut seen = BTreeSet::new();
    names.retain(|n| n != name && seen.insert(n.clone()));
    names
}

/// A warning when two sets of sequence names share nothing as written but
/// would if they were spelled the same way. Two sets that are simply about
/// different sequences are not a mistake, and neither is a set that already
/// shares a name with the other.
pub fn name_mismatch(func: &str, a: &BTreeSet<&str>, b: &BTreeSet<&str>) -> Option<String> {
    if a.is_empty() || b.is_empty() || a.iter().any(|name| b.contains(name)) {
        return None;
    }
    let b_canonical: BTreeSet<&str> = b.iter().map(|n| canonical(n)).collect();
    if !a.iter().any(|name| b_canonical.contains(canonical(name))) {
        return None;
    }
    let sample = |names: &BTreeSet<&str>| {
        let shown: Vec<&str> = names.iter().take(3).copied().collect();
        let more = if names.len() > shown.len() {
            ", ..."
        } else {
            ""
        };
        format!("{}{more}", shown.join(", "))
    };
    // Whether the prefix alone accounts for it, or only the mitochondrion's
    // two names do.
    let b_bare: BTreeSet<&str> = b.iter().map(|n| without_prefix(n)).collect();
    let advice = if a.iter().any(|name| b_bare.contains(without_prefix(name))) {
        "Make them agree with strip_chr() or add_chr() on one of the tables."
    } else {
        "The mitochondrial sequence is M in one and MT in the other: rename it in one of them."
    };
    Some(format!(
        "{func}(): the two inputs name no sequence the same way: the first has {}, the second has {}. \
         Nothing will overlap. {advice}",
        sample(a),
        sample(b)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spellings_cover_the_prefix_and_the_mitochondrion() {
        assert_eq!(other_spellings("chr1"), vec!["1"]);
        assert_eq!(other_spellings("1"), vec!["chr1"]);
        assert_eq!(other_spellings("chrM"), vec!["M", "MT", "chrMT"]);
        assert_eq!(other_spellings("MT"), vec!["chrMT", "chrM", "M"]);
    }
}
