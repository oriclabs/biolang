//! The builtin table: every name is registered once.

use bl_runtime::builtins::builtin_registrations;
use std::collections::BTreeMap;

#[test]
fn every_builtin_is_registered_exactly_once() {
    let mut seen: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (name, arity) in builtin_registrations() {
        seen.entry(name).or_default().push(format!("{arity:?}"));
    }
    let repeated: Vec<String> = seen
        .iter()
        .filter(|(_, arities)| arities.len() > 1)
        .map(|(name, arities)| format!("{name}: {}", arities.join(" | ")))
        .collect();
    assert!(
        repeated.is_empty(),
        "{} builtins are registered more than once:\n{}",
        repeated.len(),
        repeated.join("\n")
    );
}

/// Each of these was registered twice with different arities, and the one
/// that survived was not the arity of the implementation a call reaches.
#[test]
fn a_builtin_has_the_arity_of_the_implementation_that_runs() {
    let registered: BTreeMap<&str, String> = builtin_registrations()
        .into_iter()
        .map(|(name, arity)| (name, format!("{arity:?}")))
        .collect();
    for (name, arity) in [
        ("flank", "Range(2, 3)"),
        ("gc_bias", "Range(1, 2)"),
        ("variant_summary", "Range(1, 2)"),
        ("vcf_filter", "Range(1, 3)"),
        ("trim_quality", "Range(2, 3)"),
        ("rank", "Range(1, 3)"), // rank(table, column, {by}) ranks within groups
        ("concat", "AtLeast(2)"),
        ("kaplan_meier", "Range(1, 3)"),
        ("csv", "Range(1, 2)"),
        ("write_csv", "Range(2, 3)"),
    ] {
        assert_eq!(
            registered.get(name).map(String::as_str),
            Some(arity),
            "{name}"
        );
    }
}
