//! Rooting, pruning, ordering, comparing and joining against ape and
//! phangorn, and Newick and Nexus round trips.
//!
//! The numbers are in `fixtures/trees`, written by `make.R` there.

use bl_core::bio_core::phylo_tree::{compare, Tree};
use bl_core::value::{Table, Value};

fn run(code: &str) -> Result<Value, String> {
    let tokens = bl_lexer::Lexer::new(code)
        .tokenize()
        .map_err(|e| e.into_info().message)?;
    let parsed = bl_parser::Parser::new(tokens)
        .parse()
        .map_err(|e| e.into_info().message)?;
    if let Some(error) = parsed.errors.first() {
        return Err(error.message.clone());
    }
    bl_runtime::Interpreter::new()
        .run(&parsed.program)
        .map_err(|e| e.into_info().message)
}

fn fixture(name: &str) -> Vec<Vec<String>> {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/trees/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
    .lines()
    .map(|l| l.split('\t').map(String::from).collect())
    .collect()
}

fn tree_of(value: Value) -> Tree {
    let Value::Table(table) = value else {
        panic!("not a tree: {value:?}")
    };
    from_table(&table)
}

fn from_table(table: &Table) -> Tree {
    let rows = table
        .rows
        .iter()
        .map(|row| {
            let (Value::Int(parent), Value::Str(label), Value::Float(length)) =
                (&row[1], &row[2], &row[3])
            else {
                panic!("{row:?}")
            };
            (usize::try_from(*parent).ok(), label.to_string(), *length)
        })
        .collect();
    Tree::new(rows).unwrap()
}

fn parse(newick: &str) -> Tree {
    tree_of(run(&format!("nw_parse(\"{newick}\")")).unwrap())
}

fn names(list: &str) -> String {
    let quoted: Vec<String> = list.split(' ').map(|n| format!("\"{n}\"")).collect();
    format!("[{}]", quoted.join(", "))
}

fn tips(tree: &Tree) -> Vec<String> {
    tree.tips()
        .into_iter()
        .map(|t| tree.nodes[t].label.clone())
        .collect()
}

/// Inner names of each group of tips, whichever side of the root it is on.
fn support(tree: &Tree) -> Vec<(Vec<String>, String)> {
    let all = {
        let mut all = tips(tree);
        all.sort();
        all
    };
    let mut out: Vec<(Vec<String>, String)> = (1..tree.nodes.len())
        .filter(|&i| !tree.is_tip(i) && !tree.nodes[i].label.is_empty())
        .map(|i| {
            let mut below: Vec<String> = Vec::new();
            let mut stack = vec![i];
            while let Some(j) = stack.pop() {
                if tree.is_tip(j) {
                    below.push(tree.nodes[j].label.clone());
                }
                stack.extend(&tree.nodes[j].children);
            }
            below.sort();
            if below.contains(&all[0]) {
                below = all.iter().filter(|n| !below.contains(n)).cloned().collect();
            }
            (below, tree.nodes[i].label.clone())
        })
        .filter(|(group, _)| group.len() > 1)
        .collect();
    out.sort();
    out.dedup();
    out
}

#[test]
fn changes_to_trees_agree_with_ape_and_phangorn() {
    let mut seen = std::collections::BTreeMap::new();
    for row in &fixture("operations.tsv")[1..] {
        let [op, tree, argument, want] = row.as_slice() else {
            panic!()
        };
        let before = parse(tree);
        let call = match op.as_str() {
            "reroot" => format!("tree_reroot(\"{tree}\", {})", names(argument)),
            "midpoint" => format!("tree_midpoint_root(nw_parse(\"{tree}\"))"),
            "drop" => format!("tree_prune(\"{tree}\", {})", names(argument)),
            "keep" => format!(
                "tree_prune(\"{tree}\", {}, {{keep: true}})",
                names(argument)
            ),
            // ape puts the largest first unless told otherwise.
            _ => format!("tree_ladderize(\"{tree}\", {{largest_first: true}})"),
        };
        let got = tree_of(run(&call).unwrap());
        *seen.entry(op.clone()).or_insert(0) += 1;
        if op == "ladderize" {
            assert_eq!(compare(&got, &before, true).unwrap().distance, 0);
            assert_eq!(tips(&got).join(" "), *want, "{tree}");
            continue;
        }
        let want = parse(want);
        let apart = compare(&got, &want, true).unwrap();
        assert_eq!(apart.distance, 0, "{op} {argument}: {apart:?}");
        if got.nodes.len() == 1 {
            // ape keeps the branch of a tip that is alone; here it has none.
            continue;
        }
        // ape leaves the whole branch on one side of the new root.
        let apart = compare(&got, &want, op != "reroot").unwrap();
        assert!(apart.weighted < 1e-9, "{op} {argument}: {apart:?}");
        if op == "reroot" || op == "midpoint" {
            assert!(compare(&got, &before, false).unwrap().weighted < 1e-9);
            // Support values stay with their groups. The two branches at the
            // old root are one branch now, so one of their two values goes.
            let (now, then) = (support(&got), support(&before));
            assert!(now.iter().all(|s| then.contains(s)), "{op} {argument}");
            let groups = |all: &[(Vec<String>, String)]| {
                let mut out: Vec<Vec<String>> = all.iter().map(|s| s.0.clone()).collect();
                out.dedup();
                out
            };
            assert_eq!(groups(&now), groups(&then), "{op} {argument}");
        }
        if op == "reroot" {
            let root = &got.nodes[0].children;
            let (a, b) = (got.nodes[root[0]].length, got.nodes[root[1]].length);
            assert!((a - b).abs() < 1e-12, "half way by default");
        }
    }
    println!("{seen:?}");
}

#[test]
fn distances_between_trees_agree_with_phangorn() {
    let field = |value: &Value, key: &str| match value {
        Value::Record(map) => match &map[key] {
            Value::Int(n) => *n as f64,
            Value::Float(f) => *f,
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    };
    let rows = fixture("distances.tsv");
    for row in &rows[1..] {
        let got = run(&format!("robinson_foulds(\"{}\", \"{}\")", row[0], row[1])).unwrap();
        for (key, i) in [
            ("distance", 2),
            ("normalized", 3),
            ("weighted", 5),
            ("branch_score", 6),
        ] {
            let want: f64 = row[i].parse().unwrap();
            assert!(
                (field(&got, key) - want).abs() < 1e-9,
                "{key}: {got}, phangorn {want}"
            );
        }
        if row[4] != "NA" {
            let got = run(&format!(
                "robinson_foulds(\"{}\", \"{}\", {{rooted: true}})",
                row[0], row[1]
            ))
            .unwrap();
            assert_eq!(field(&got, "distance"), row[4].parse::<f64>().unwrap());
        }
    }
    println!("{} pairs of trees", rows.len() - 1);
}

#[test]
fn joining_an_alignment_agrees_with_ape() {
    let rows = fixture("alignment.tsv");
    let field = |i: usize| {
        let all: Vec<String> = rows.iter().map(|r| format!("\"{}\"", r[i])).collect();
        all.join(", ")
    };
    let alignment = format!(
        "let aln = {{names: [{}], sequences: [{}]}}\n",
        field(0),
        field(1)
    );
    for row in &fixture("joining.tsv")[1..] {
        let model = match row[0].as_str() {
            "raw" => "p_distance",
            "JC69" => "jc",
            "K80" => "k80",
            _ => "tn93",
        };
        let Value::Matrix(m) = run(&format!(
            "{alignment}distance_matrix(aln, {{model: \"{model}\"}})"
        ))
        .unwrap() else {
            panic!()
        };
        let want: Vec<f64> = row[1].split(' ').map(|x| x.parse().unwrap()).collect();
        let mut k = 0;
        for j in 0..m.ncol {
            for i in j + 1..m.nrow {
                assert!((m.get(i, j) - want[k]).abs() < 1e-10, "{model} {i} {j}");
                k += 1;
            }
        }
        assert_eq!(k, want.len());
        let Value::Str(text) = run(&format!(
            "{alignment}to_newick(tree_ladderize(neighbor_joining(aln, {{model: \"{model}\"}})))"
        ))
        .unwrap() else {
            panic!()
        };
        let apart = compare(&parse(&text), &parse(&row[2]), false).unwrap();
        println!("{model}: {} apart {:.2e}", apart.distance, apart.weighted);
        assert_eq!(apart.distance, 0);
        assert!(apart.weighted < 1e-9, "{apart:?}");
    }
}

#[test]
fn protein_distances_follow_their_formulas() {
    // Two of eight residues differ, and the columns with a gap do not count.
    for (model, want) in [
        ("poisson", -(0.75f64).ln()),
        ("kimura_protein", -(1.0f64 - 0.25 - 0.2 * 0.0625).ln()),
    ] {
        let got = run(&format!(
            "distance_matrix([\"MKVLAW-RRS\", \"MKVIAWG-RT\"], {{model: \"{model}\"}}) |> row(0)"
        ));
        // Nine columns would be compared with the gaps counted.
        let Ok(Value::List(got)) = got else {
            panic!("{got:?}")
        };
        let Value::Float(got) = got[1] else {
            panic!("{got:?}")
        };
        assert!((got - want).abs() < 1e-12, "{model}: {got} {want}");
    }
}

#[test]
fn newick_survives_a_round_trip() {
    for text in [
        "(a:0.1,(b:1e-7,c:123456.75)95:0.25,d:-0.5)root;",
        "((a,b)x,(c,d)y);",
        "('Homo sapiens':1,'it''s (here), [now]:;':2,under_score:3);",
        "(a:1,b:2):0.5;",
        "a;",
    ] {
        let code = format!("let t = nw_parse(\"{text}\")\nlet again = nw_parse(to_newick(t))\n[t == again, to_newick(t), to_newick(again)]");
        let Value::List(out) = run(&code).unwrap() else {
            panic!()
        };
        assert_eq!(out[0], Value::Bool(true), "{text}: {}", out[1]);
        assert_eq!(out[1], out[2]);
    }
    assert_eq!(
        run("to_newick(nw_parse(\"('Homo sapiens':1,'it''s':2,under_score:3);\"))"),
        Ok(Value::Str(
            "('Homo sapiens':1,'it''s':2,under_score:3);".into()
        ))
    );
    assert_eq!(
        run("to_newick(nw_parse(\"((a,b),c);\"))"),
        Ok(Value::Str("((a,b),c);".into()))
    );
}

#[test]
fn nexus_survives_a_round_trip() {
    let code = "let first = nw_parse(\"(('Homo sapiens':0.5,'it''s':1):0.25,c:2)r;\")
let trees = {one: first, 'two': \"(c,('it''s','Homo sapiens'));\"}
";
    for options in ["", ", {translate: false}"] {
        let code = code.replace("'two'", "two");
        let Value::List(out) = run(&format!(
            "{code}let text = to_nexus(trees{options})\nlet back = nexus_trees(text)\n[back |> map(|t| t.name), back |> map(|t| t.rooted), nw_parse(back[0].newick) == first, to_nexus(back{options}) == text, robinson_foulds(back[1].newick, trees.two, {{rooted: true}}).distance, text]"
        ))
        .unwrap() else {
            panic!()
        };
        assert_eq!(format!("{}", out[0]), "[one, two]");
        assert_eq!(format!("{}", out[1]), "[true, true]");
        assert_eq!(out[2], Value::Bool(true), "{}", out[5]);
        assert_eq!(out[3], Value::Bool(true), "{}", out[5]);
        assert_eq!(out[4], Value::Int(0));
    }
}

#[test]
fn nexus_as_programs_write_it() {
    let text = "#NEXUS\\n[a comment; with a semicolon]\\nBegin Taxa;\\n Dimensions ntax=3;\\n Taxlabels 'A b' C D;\\nEnd;\\nBEGIN TREES;\\n\\tTranslate 1 'A b', t2 C,\\n 3 D ;\\n tree * best = [&U] [&lnP=-1.0] ((1:0.1[&rate=2],t2:0.2)[&posterior=0.9]:0.3,3:0.5);\\nutree 'other tree' = (3,\\n  (1,t2));\\nEnd;\\n";
    let Ok(Value::List(out)) = run(&format!("nexus_trees(\"{text}\")")) else {
        panic!()
    };
    assert_eq!(out.len(), 2);
    assert_eq!(
        format!("{}", out[0]),
        "{name: best, newick: (('A b':0.1,C:0.2):0.3,D:0.5);, rooted: false}"
    );
    assert!(format!("{}", out[1]).contains("other tree"));
    // nexus_tree is the first of them.
    assert_eq!(
        run(&format!("nexus_tree(\"{text}\")")),
        Ok(Value::Str("(('A b':0.1,C:0.2):0.3,D:0.5);".into()))
    );
}

#[test]
fn a_tree_can_be_given_in_three_ways() {
    let code = "let nj = neighbor_joining([[0, 5, 9, 9], [5, 0, 10, 10], [9, 10, 0, 8], [9, 10, 8, 0]])
let text = to_newick(nj)
[to_newick(tree_prune(nj, \"node_0\")), to_newick(tree_prune(text, \"node_0\")), to_newick(tree_prune(nw_parse(text), \"node_0\"))]";
    let Value::List(out) = run(code).unwrap() else {
        panic!()
    };
    assert_eq!(out[0], out[1]);
    assert_eq!(out[1], out[2]);
    // UPGMA's text has a pair of brackets too many, which is no obstacle.
    assert_eq!(
        run("robinson_foulds(\"(((a:1,b:1):1,c:2));\", \"((a:1,b:1):1,c:2);\", {rooted: true}).weighted"),
        Ok(Value::Float(0.0))
    );
    // And a table can be drawn.
    let Ok(Value::Str(svg)) = run("phylo_tree(tree_midpoint_root(\"(a:1,(b:2,'c d':5):1,e:1);\"))")
    else {
        panic!()
    };
    assert!(svg.contains("c d") && !svg.contains("'c"), "{svg}");
}

#[test]
fn negative_branches_do_not_confuse_distances() {
    // Walking to the nearest ancestor by distance went wrong here.
    let got = run("nw_to_distance_matrix(nw_parse(\"((a:1,b:1):-0.5,c:2);\"))[0].b");
    assert_eq!(got, Ok(Value::Float(2.0)));
}

#[test]
fn mistakes_are_explained() {
    for (code, said) in [
        (
            "tree_reroot(\"((a,b),(c,d));\", [\"a\", \"c\"])",
            "no branch separates the outgroup from the other tips: 'b'",
        ),
        (
            "tree_reroot(\"((a,b),(c,d));\", \"z\")",
            "no tip is named 'z'",
        ),
        ("tree_reroot(\"((a,b),(c,d));\", [])", "outgroup is empty"),
        (
            "tree_reroot(\"((a,b),(c,d));\", \"a\", {position: 2})",
            "from 0 to 1",
        ),
        (
            "tree_midpoint_root(\"((a,b),(c,d));\")",
            "no branch lengths",
        ),
        (
            "tree_prune(\"((a,b),(c,d));\", [\"a\", \"b\", \"c\", \"d\"])",
            "no tip would be left",
        ),
        (
            "tree_prune(\"((a,a),(c,d));\", \"c\")",
            "two tips are named 'a'",
        ),
        (
            "robinson_foulds(\"((a,b),c);\", \"((a,b),d);\")",
            "only the first has c; only the second has d",
        ),
        ("robinson_foulds(\"(a,b);\", 5)", "Newick text"),
        (
            "nexus_trees(\"#NEXUS begin trees; end;\")",
            "no tree statement",
        ),
        (
            "distance_matrix([\"ACGT\", \"ACGA\"], {model: \"k2\"})",
            "\"k80\"",
        ),
        (
            "neighbor_joining([\"AAAAAAAA\", \"CCCCCCCC\"], {model: \"jc\"})",
            "too different",
        ),
    ] {
        let message = run(code).expect_err(code);
        assert!(message.contains(said), "{code}: {message}");
    }
    assert_eq!(
        run("robinson_foulds(\"((a,b),c);\", \"((a,b),d);\", {shared_tips: true}).left_out"),
        Ok(Value::List(
            vec![Value::Str("c".into()), Value::Str("d".into())].into()
        ))
    );
}
