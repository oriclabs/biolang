//! Static name and arity checks: what `bl check` finds before a script runs.

use bl_runtime::resolve::{check_names, Finding, Severity};

fn parse(source: &str) -> bl_core::ast::Program {
    let tokens = bl_lexer::Lexer::new(source).tokenize().expect("lexes");
    let parsed = bl_parser::Parser::new(tokens).parse().expect("parses");
    assert!(!parsed.has_errors(), "{:?}", parsed.errors);
    parsed.program
}

fn findings_with(source: &str, imports: &dyn Fn(&str) -> Option<Vec<String>>) -> Vec<Finding> {
    check_names(&parse(source), imports)
}

fn findings(source: &str) -> Vec<Finding> {
    findings_with(source, &|_| None)
}

fn errors(source: &str) -> Vec<String> {
    findings(source)
        .into_iter()
        .filter(|f| f.severity == Severity::Error)
        .map(|f| f.message)
        .collect()
}

fn warnings(source: &str) -> Vec<String> {
    findings(source)
        .into_iter()
        .filter(|f| f.severity == Severity::Warning)
        .map(|f| f.message)
        .collect()
}

#[test]
fn a_misspelled_variable_is_reported_with_a_suggestion() {
    let found = errors("let count = 1\nprintln(cuont)\n");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("'cuont' is not defined"), "{found:?}");
    assert!(found[0].contains("did you mean 'count'?"), "{found:?}");
}

#[test]
fn a_misspelled_builtin_is_reported_with_a_suggestion() {
    let found = errors("println(lenn([1, 2]))\n");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("'lenn' is not defined"), "{found:?}");
    assert!(found[0].contains("did you mean 'len'?"), "{found:?}");
}

#[test]
fn the_span_points_at_the_name() {
    let source = "let a = 1\nprintln(a + bogus)\n";
    let found = findings(source);
    assert_eq!(found.len(), 1);
    assert_eq!(&source[found[0].span.start..found[0].span.end], "bogus");
}

#[test]
fn assigning_to_a_name_never_declared_is_reported() {
    let found = errors("total = 1\n");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("'total' is not defined"), "{found:?}");
}

#[test]
fn every_way_of_binding_a_name_is_understood() {
    let source = r#"
import "singlecell" as sc
from "helpers" import tidy, load_all
enum Strand { Plus, Minus, Unknown(reason) }
struct Peak { chrom: Str, start: Int }

let reads = [{id: "r1", seq: "ACGT", q: 30}, {id: "r2", seq: "GG", q: 12}]
let [first, second] = reads
let {id, seq} = first
const LIMIT = 20
cache ?= {}

fn later_helper(x) { x + 1 }
fn uses_a_later_function(n) { helper_defined_after(n) }
fn helper_defined_after(n) { n * 2 }
fn fact(n) { if n <= 1 { 1 } else { n * fact(n - 1) } }
fn with_defaults(a, b = a + 1, ...rest) { [a, b, len(rest)] }

for r in reads { println(r.id) }
for [i, r] in enumerate(reads) { println(i) }
for {id, q} in reads { println(q) }

let good = reads |> filter(|r| r.q >= LIMIT) |> map(|r| r.seq)
let squares = [x * x for x in range(1, 4) if x > 1]
let lookup = {name: len(name) for name in ["r1", "r22"]}
let total = reads |> map(|r| r.q) |> into qs
println(qs)
let tapped = reads |>> println(len(_))
let via_then = reads |> then rs -> len(rs)

let label = match first.q {
  0 => "none",
  n if n > 20 => f"high {n}",
  _ => "low"
}
let s = Plus
let reason = match Unknown("gap") {
  Unknown(why) => why,
  Plus | Minus => "known",
  _ => "?"
}
let checked = try { error("x") } catch e { e }
let model = lm(~y ~ x + q, reads)
let p = Peak { chrom: "chr1", start: 5 }
with {threshold: 3, name: "t"} { println(threshold, name) }
let mapped = sc.load("x")
let cleaned = tidy(load_all())
let doubled = do |v| let w = v * 2
  w
end
let counter = 0
counter = counter + 1
let grid = [[0, 0], [0, 0]]
grid[0] = [1, 1]
println(later_helper(1), uses_a_later_function(2), fact(3), with_defaults(1))
println(second, id, seq, s, label, reason, checked, model, p, mapped, cleaned, doubled)
println(good, squares, lookup, total, tapped, via_then, cache, counter, grid)
"#;
    let found = findings(source);
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn a_name_from_an_import_without_as_is_known_when_its_exports_are() {
    let imports = |path: &str| match path {
        "qc.bl" => Some(vec!["trim_reads".to_string()]),
        _ => None,
    };
    let found = findings_with(
        "import \"qc.bl\"\ntrim_reads([])\ntrim_read([])\n",
        &imports,
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].message.contains("'trim_read' is not defined"));
    assert!(found[0].message.contains("did you mean 'trim_reads'?"));
}

#[test]
fn an_import_whose_exports_are_unknown_silences_name_errors() {
    // Its names could be anything, so nothing can be called undefined.
    let found = findings("import \"somewhere\"\nmystery_function(1)\n");
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn a_with_block_over_a_computed_record_can_define_any_name() {
    let found = findings("let cfg = {depth: 3}\nwith cfg { println(depth) }\n");
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn a_builtin_called_with_the_wrong_number_of_arguments_is_reported() {
    let found = errors("println(len([1], 2))\n");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("len() takes 1 argument, but 2 are given"),
        "{found:?}"
    );
}

#[test]
fn a_piped_value_counts_as_the_first_argument() {
    assert!(errors("[1, 2] |> len()\n").is_empty());
    let found = errors("[1, 2] |> len(3)\n");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("len() takes 1 argument, but 2 are given"),
        "{found:?}"
    );
}

#[test]
fn a_named_argument_to_a_builtin_is_reported() {
    let found = errors("round(3.14159, digits: 2)\n");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("round() takes positional arguments only"),
        "{found:?}"
    );
}

#[test]
fn higher_order_builtins_are_left_to_check_their_own_arguments() {
    assert!(errors("map([1], |x| x)\nsort_by([1], |a, b| a - b)\n").is_empty());
}

#[test]
fn a_missing_argument_to_a_user_function_is_reported() {
    let found = errors("fn area(w, h) { w * h }\narea(3)\n");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("area() is missing an argument for 'h'"),
        "{found:?}"
    );
}

#[test]
fn extra_arguments_to_a_user_function_are_a_warning() {
    // The interpreter ignores them, which hides the mistake.
    let found = warnings("fn area(w, h) { w * h }\narea(3, 4, 5)\n");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("area() takes 2 arguments, but 3 are given"),
        "{found:?}"
    );
    assert!(errors("fn area(w, h) { w * h }\narea(3, 4, 5)\n").is_empty());
}

#[test]
fn defaults_rest_parameters_and_named_arguments_satisfy_a_user_function() {
    let source =
        "fn f(a, b = 2, ...rest) { a }\nf(1)\nf(1, 2, 3, 4)\nfn g(x, y) { x }\ng(y: 1, x: 2)\n";
    assert!(findings(source).is_empty(), "{:?}", findings(source));
}

#[test]
fn a_user_function_that_shadows_a_builtin_is_checked_as_the_user_function() {
    assert!(findings("fn len(a, b) { a }\nlen(1, 2)\n").is_empty());
}

#[test]
fn a_name_rebound_to_something_else_is_not_arity_checked() {
    // `area` is reassigned, so the call may reach a different function.
    let source = "fn area(w, h) { w * h }\nlet area2 = area\nlet f = |x| x\nf(1, 2)\n";
    assert!(errors(source).is_empty(), "{:?}", errors(source));
}

#[cfg(feature = "native")]
#[test]
fn the_list_of_all_builtins_matches_the_native_registrations() {
    let mut names: Vec<&str> = bl_runtime::builtins::builtin_registrations()
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    names.sort_unstable();
    names.dedup();
    let listed: Vec<&str> = bl_runtime::resolve::ALL_BUILTINS
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    if listed != names {
        if std::env::var_os("BL_BLESS_BUILTINS").is_some() {
            let header: String = bl_runtime::resolve::ALL_BUILTINS
                .lines()
                .filter(|line| line.starts_with('#'))
                .map(|line| format!("{line}\n"))
                .collect();
            let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/all_builtins.txt");
            std::fs::write(path, header + &names.join("\n") + "\n").expect("writes the list");
            return;
        }
        panic!(
            "src/all_builtins.txt is out of date ({} listed, {} registered). Regenerate it with \
             BL_BLESS_BUILTINS=1 cargo test -p biolang-runtime --test resolve_tests",
            listed.len(),
            names.len()
        );
    }
}

#[test]
fn a_one_letter_name_gets_no_guess() {
    let found = findings("let x = 1\nprintln(y)\n");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        !found[0].message.contains("did you mean"),
        "{}",
        found[0].message
    );
}

// A stage's name is bound to its result for the stages after it.
#[test]
fn a_later_stage_can_use_an_earlier_stage_by_name() {
    assert!(
        findings("pipeline p {\n  stage a -> 1\n  stage b -> a + 1\n}\nprintln(p)\n").is_empty()
    );
    assert_eq!(
        errors("pipeline p {\n  stage a -> 1\n  stage b -> c + 1\n}\n").len(),
        1
    );
}

/// `x.f(a)` calls the function f(x, a); a record's own field is called only
/// when it holds a function. So with a field named like a function, `r.count()`
/// calls count(r), not the field, which is easy to misread.
#[test]
fn calling_a_record_field_that_holds_a_value_is_reported() {
    let found = warnings("let r = {count: 5, name: \"a\"}\nr.count()\n");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("`r.count()` calls the function count(r)"),
        "{found:?}"
    );
    assert!(found[0].contains("write `r.count`"), "{found:?}");
}

#[test]
fn calling_a_field_that_holds_a_function_or_a_plain_method_is_not_reported() {
    // A field holding a function is called.
    assert!(warnings("let r = {count: |x| x}\nr.count(1)\n").is_empty());
    // No field of that name: the usual chain.
    assert!(warnings("let r = {n: 5}\nr.keys()\n").is_empty());
    assert!(warnings("[1, 2].map(|x| x * 2)\n").is_empty());
    // `r` bound more than once: what it holds is not certain.
    assert!(warnings("let r = {count: 5}\nr = [1, 2]\nr.count()\n").is_empty());
}
