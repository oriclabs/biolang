//! The same data gives the same answer every time. A `HashMap` hands out its
//! entries in another order each time it is made, so a result that follows that
//! order, or lets it break a tie, changes from run to run.
#![cfg(feature = "native")]

use bl_lexer::Lexer;
use bl_parser::Parser;
use bl_runtime::Interpreter;

fn shown(code: &str) -> String {
    let tokens = Lexer::new(code).tokenize().unwrap();
    let program = Parser::new(tokens).parse().unwrap();
    match Interpreter::new().run(&program.program) {
        Ok(value) => format!("{value}"),
        Err(e) => panic!("{code}: {}", e.message),
    }
}

#[test]
fn ties_and_groups_do_not_follow_hash_order() {
    let setup = r#"
let ring = range(0, 16) |> map(|i| range(0, 16) |> map(|j|
  if (i + 1) % 16 == j or (j + 1) % 16 == i then 1.0 else 0.0))
let grid = range(0, 36) |> map(|i| [(i % 6) * 1.0, floor(i / 6) * 1.0])
let rows = table(range(0, 40) |> map(|i| {g: f"g{i % 11}", v: i}))
let weights = table(range(0, 12) |> map(|i| {from: f"a{i}", to: f"a{(i * 5 + 1) % 12}", weight: 1.0}))
"#;
    for call in [
        "leiden(ring)",
        "louvain_cluster(grid, 4)",
        "leiden_cluster(grid, 4)",
        "group_apply(rows, \"g\", |key, part| key)",
        "group_apply([{g: \"x\"}, {g: \"y\"}, {g: \"z\"}, {g: \"w\"}], \"g\", |key, part| key)",
        "str(degree_centrality(weights))",
        "str(betweenness_centrality(weights))",
        "str(msa([\"ACGTTGCA\", \"TGCAACGT\", \"CCGTAGGA\", \"GATTACAA\"]))",
        "str(phylo_tree(\"(((A:1,B:1):1,C:1):1,(D:1,E:1):1);\"))",
    ] {
        let code = format!("{setup}{call}");
        let first = shown(&code);
        for _ in 0..12 {
            assert_eq!(shown(&code), first, "{call}");
        }
    }
}
