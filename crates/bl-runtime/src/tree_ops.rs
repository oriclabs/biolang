//! Rooting, pruning, ordering and comparing trees, and reading and writing
//! Nexus trees. The work on trees is in `bio_core::phylo_tree`.

use crate::phylo::{nodes_to_table, parse_newick, Node as Row};
use crate::text_files::{bool_option, list, options_arg, record, str_arg, type_error};
use bl_core::bio_core::phylo_tree::{compare, quoted, quoted_nexus, Tree};
use bl_core::error::Result;
use bl_core::value::{Arity, Table, Value};
use std::collections::HashMap;

pub fn tree_ops_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("tree_reroot", Arity::Range(2, 3)),
        ("tree_midpoint_root", Arity::Exact(1)),
        ("tree_prune", Arity::Range(2, 3)),
        ("tree_ladderize", Arity::Range(1, 2)),
        ("robinson_foulds", Arity::Range(2, 3)),
        ("nexus_trees", Arity::Exact(1)),
        ("to_nexus", Arity::Range(1, 2)),
    ]
}

pub fn is_tree_ops_builtin(name: &str) -> bool {
    tree_ops_builtin_list().iter().any(|(n, _)| *n == name)
}

pub fn call_tree_ops_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "tree_reroot" => tree_reroot(&args),
        "tree_midpoint_root" => {
            let func = "tree_midpoint_root";
            let tree = read_tree(&args[0], func)?;
            Ok(tree_value(
                &tree.midpoint().map_err(|e| type_error(func, e))?,
            ))
        }
        "tree_prune" => tree_prune(&args),
        "tree_ladderize" => tree_ladderize(&args),
        "robinson_foulds" => robinson_foulds(&args),
        "nexus_trees" => {
            let text = str_arg(&args, 0, "nexus_trees", "the text of a Nexus file")?;
            let trees = read_nexus(text).map_err(|e| type_error("nexus_trees", e))?;
            Ok(list(trees.into_iter().map(|t| {
                record(vec![
                    ("name", Value::Str(t.name)),
                    ("rooted", t.rooted.map_or(Value::Nil, Value::Bool)),
                    ("newick", Value::Str(t.newick)),
                ])
            })))
        }
        "to_nexus" => to_nexus(&args),
        _ => unreachable!("claimed by is_tree_ops_builtin"),
    }
}

/// A tree given as the table of nw_parse, as Newick text, or as the list of
/// nodes neighbor_joining returns.
pub(crate) fn read_tree(value: &Value, func: &str) -> Result<Tree> {
    let rows: Vec<(Option<usize>, String, f64)> = match value {
        Value::Table(table) => table_rows(table, func)?,
        Value::Str(newick) => {
            let nodes = parse_newick(newick)?;
            nodes
                .into_iter()
                .map(|n| (usize::try_from(n.parent).ok(), n.label, n.branch_length))
                .collect()
        }
        Value::List(items) if matches!(items.first(), Some(Value::Record(_))) => {
            let mut rows: Vec<(Option<usize>, String, f64)> =
                vec![(None, String::new(), 0.0); items.len()];
            for (i, item) in items.iter().enumerate() {
                let Value::Record(node) = item else {
                    return Err(not_a_tree(value, func));
                };
                let (Some(Value::Str(name)), Some(Value::List(children))) =
                    (node.get("name"), node.get("children"))
                else {
                    return Err(not_a_tree(value, func));
                };
                rows[i].2 = number(node.get("distance"));
                // The names of inner nodes are only made up to tell them apart.
                if children.is_empty() {
                    rows[i].1 = name.to_string();
                }
                for child in children.iter() {
                    match child {
                        Value::Int(c) if (0..items.len() as i64).contains(c) => {
                            rows[*c as usize].0 = Some(i);
                        }
                        other => {
                            return Err(type_error(
                                func,
                                format!(
                                    "a node has the child {other}, but the tree has {} nodes",
                                    items.len()
                                ),
                            ))
                        }
                    }
                }
            }
            rows
        }
        _ => return Err(not_a_tree(value, func)),
    };
    Tree::new(rows).map_err(|e| type_error(func, e))
}

fn not_a_tree(value: &Value, func: &str) -> bl_core::error::BioLangError {
    type_error(
        func,
        format!(
            "a tree is the Table of nw_parse(), Newick text, or the result of neighbor_joining(), got {}",
            value.type_of()
        ),
    )
}

fn number(value: Option<&Value>) -> f64 {
    match value {
        Some(Value::Float(f)) if !f.is_nan() => *f,
        Some(Value::Int(n)) => *n as f64,
        _ => 0.0,
    }
}

fn table_rows(table: &Table, func: &str) -> Result<Vec<(Option<usize>, String, f64)>> {
    let column = |name: &str| {
        table.col_index(name).ok_or_else(|| {
            type_error(
                func,
                format!("the tree table has no column '{name}'; nw_parse() makes one that has"),
            )
        })
    };
    let (node, parent, label, length) = (
        column("node")?,
        column("parent")?,
        column("label")?,
        column("branch_length")?,
    );
    let mut place = HashMap::new();
    for (i, row) in table.rows.iter().enumerate() {
        let Value::Int(id) = &row[node] else {
            return Err(type_error(
                func,
                format!("row {} has no node number", i + 1),
            ));
        };
        if place.insert(*id, i).is_some() {
            return Err(type_error(func, format!("node {id} is in the table twice")));
        }
    }
    table
        .rows
        .iter()
        .map(|row| {
            let above = match &row[parent] {
                Value::Int(p) if *p >= 0 => Some(*place.get(p).ok_or_else(|| {
                    type_error(func, format!("node {p} is a parent but not in the table"))
                })?),
                _ => None,
            };
            let name = match &row[label] {
                Value::Str(s) => s.to_string(),
                _ => String::new(),
            };
            Ok((above, name, number(row.get(length))))
        })
        .collect()
}

pub(crate) fn tree_value(tree: &Tree) -> Value {
    let rows: Vec<Row> = tree
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| Row {
            id: i as i64,
            parent: n.parent.map_or(-1, |p| p as i64),
            label: n.label.clone(),
            branch_length: n.length,
        })
        .collect();
    nodes_to_table(&rows)
}

/// One name or a list of them.
fn names(value: &Value, func: &str, what: &str) -> Result<Vec<String>> {
    let bad = |v: &Value| {
        type_error(
            func,
            format!(
                "{what} is a tip's name or a List of them, got {}",
                v.type_of()
            ),
        )
    };
    match value {
        Value::Str(name) => Ok(vec![name.to_string()]),
        Value::List(items) => items
            .iter()
            .map(|item| match item {
                Value::Str(name) => Ok(name.to_string()),
                other => Err(bad(other)),
            })
            .collect(),
        other => Err(bad(other)),
    }
}

fn tree_reroot(args: &[Value]) -> Result<Value> {
    let func = "tree_reroot";
    let options = options_arg(args, 2, func, &["position"])?;
    let share = match options.get("position") {
        None | Some(Value::Nil) => 0.5,
        Some(v @ (Value::Float(_) | Value::Int(_))) if (0.0..=1.0).contains(&number(Some(v))) => {
            number(Some(v))
        }
        Some(other) => {
            return Err(type_error(
                func,
                format!("position is the share of the branch between the outgroup and the root, from 0 to 1, got {other}"),
            ))
        }
    };
    let tree = read_tree(&args[0], func)?;
    let outgroup = names(&args[1], func, "the outgroup")?;
    Ok(tree_value(
        &tree
            .reroot(&outgroup, share)
            .map_err(|e| type_error(func, e))?,
    ))
}

fn tree_prune(args: &[Value]) -> Result<Value> {
    let func = "tree_prune";
    let options = options_arg(args, 2, func, &["keep"])?;
    let keep = bool_option(&options, "keep", func)?.unwrap_or(false);
    let tree = read_tree(&args[0], func)?;
    let tips = names(&args[1], func, "what to prune")?;
    Ok(tree_value(
        &tree.prune(&tips, keep).map_err(|e| type_error(func, e))?,
    ))
}

fn tree_ladderize(args: &[Value]) -> Result<Value> {
    let func = "tree_ladderize";
    let options = options_arg(args, 1, func, &["largest_first"])?;
    let first = bool_option(&options, "largest_first", func)?.unwrap_or(false);
    Ok(tree_value(&read_tree(&args[0], func)?.ladderize(!first)))
}

fn robinson_foulds(args: &[Value]) -> Result<Value> {
    let func = "robinson_foulds";
    let options = options_arg(args, 2, func, &["rooted", "shared_tips"])?;
    let rooted = bool_option(&options, "rooted", func)?.unwrap_or(false);
    let shared = bool_option(&options, "shared_tips", func)?.unwrap_or(false);
    let (mut a, mut b) = (read_tree(&args[0], func)?, read_tree(&args[1], func)?);
    let fail = |e: String| type_error(func, e);
    let mut left_out = Vec::new();
    if shared {
        let (x, y) = (a.tip_index().map_err(fail)?, b.tip_index().map_err(fail)?);
        let common: Vec<String> = x
            .keys()
            .filter(|n| y.contains_key(*n))
            .map(|n| n.to_string())
            .collect();
        if common.is_empty() {
            return Err(type_error(func, "the trees have no tip in common"));
        }
        left_out = x
            .keys()
            .chain(y.keys())
            .filter(|n| !(x.contains_key(*n) && y.contains_key(*n)))
            .map(|n| n.to_string())
            .collect();
        left_out.sort();
        let (p, q) = (a.prune(&common, true), b.prune(&common, true));
        (a, b) = (p.map_err(fail)?, q.map_err(fail)?);
    }
    let d = compare(&a, &b, rooted).map_err(|e| {
        type_error(
            func,
            if e.starts_with("the trees have different") {
                format!("{e}. {{shared_tips: true}} compares the tips both have")
            } else {
                e
            },
        )
    })?;
    let most = d.groups.0 + d.groups.1;
    let groups = |g: Vec<Vec<String>>| {
        list(
            g.into_iter()
                .map(|names| list(names.into_iter().map(Value::Str))),
        )
    };
    Ok(record(vec![
        ("distance", Value::Int(d.distance as i64)),
        (
            "normalized",
            Value::Float(if most == 0 {
                0.0
            } else {
                d.distance as f64 / most as f64
            }),
        ),
        ("shared", Value::Int(d.shared as i64)),
        (
            "groups",
            list([d.groups.0, d.groups.1].map(|g| Value::Int(g as i64))),
        ),
        ("weighted", Value::Float(d.weighted)),
        ("branch_score", Value::Float(d.branch_score)),
        ("only_first", groups(d.only_first)),
        ("only_second", groups(d.only_second)),
        ("rooted", Value::Bool(rooted)),
        ("tips", Value::Int(a.tips().len() as i64)),
        ("left_out", list(left_out.into_iter().map(Value::Str))),
    ]))
}

// ---------------------------------------------------------------------------
// Nexus
// ---------------------------------------------------------------------------

pub(crate) struct NexusTree {
    pub name: String,
    pub rooted: Option<bool>,
    pub newick: String,
}

/// Whether a quote after `before` opens a name; inside a word, as in O'Brien
/// or 5' end, it is an apostrophe.
fn opens_name(before: Option<char>) -> bool {
    before.is_none_or(|c| c.is_whitespace() || "(),:;=*\u{1}".contains(c))
}

/// Whether this block has trees to read. The text of others, such as NOTES,
/// follows rules of its own.
fn has_trees(command: &str) -> Option<bool> {
    let mut words = command.split_whitespace();
    words
        .next()
        .filter(|word| word.eq_ignore_ascii_case("begin"))
        .map(|_| {
            words
                .next()
                .is_some_and(|name| name.trim_matches('\'').eq_ignore_ascii_case("trees"))
        })
}

/// What comes after the `end;` of a block, which starts a line or a command.
fn after_block(text: &str) -> &str {
    let mut start = true;
    for (i, c) in text.char_indices() {
        if start && !c.is_whitespace() {
            let word = text[i..]
                .find(|c: char| !c.is_ascii_alphabetic())
                .unwrap_or(text.len() - i);
            let rest = text[i + word..].trim_start();
            let name = &text[i..i + word];
            if (name.eq_ignore_ascii_case("end") || name.eq_ignore_ascii_case("endblock"))
                && rest.starts_with(';')
            {
                return &rest[1..];
            }
        }
        start = matches!(c, ';' | '\n' | '\r') || (start && c.is_whitespace());
    }
    ""
}

/// The commands of a Nexus file: text up to a `;` that is not in quotes or in
/// a [comment]. Comments go, except one like [&R] that says how a tree is
/// rooted, which is kept as `\u{1}R`. Blocks without trees are passed over.
fn commands(text: &str) -> std::result::Result<Vec<String>, String> {
    let text = text.trim_start_matches('\u{feff}').trim_start();
    let text = match text.get(..6) {
        Some(head) if head.eq_ignore_ascii_case("#nexus") => &text[6..],
        _ => text,
    };
    let mut out: Vec<String> = Vec::new();
    let mut now = String::new();
    let (mut quote, mut depth) = (false, 0usize);
    let mut comment = String::new();
    let mut before = None;
    let mut rest = text.chars();
    while let Some(c) = rest.next() {
        if quote {
            now.push(c);
            if c == '\'' {
                // Two quotes inside a quoted name stand for one.
                if rest.as_str().starts_with('\'') {
                    now.push('\'');
                    rest.next();
                } else {
                    quote = false;
                }
            }
        } else if depth > 0 {
            match c {
                '[' => depth += 1,
                ']' => {
                    depth -= 1;
                    if depth == 0 {
                        match comment.to_ascii_uppercase().as_str() {
                            "&R" => now.push_str("\u{1}R"),
                            "&U" => now.push_str("\u{1}U"),
                            _ => {}
                        }
                        before = None;
                        continue;
                    }
                }
                _ => comment.push(c),
            }
        } else {
            match c {
                '\'' => {
                    quote = opens_name(before);
                    now.push(c);
                }
                '[' => {
                    depth = 1;
                    comment.clear();
                }
                ';' => {
                    let command = now.trim().to_string();
                    now.clear();
                    if has_trees(&command) == Some(false) {
                        rest = after_block(rest.as_str()).chars();
                    } else {
                        out.push(command);
                    }
                }
                '\n' | '\r' | '\t' => {
                    if !now.ends_with(' ') {
                        now.push(' ');
                    }
                }
                c => now.push(c),
            }
        }
        before = Some(c);
    }
    if depth > 0 {
        return Err("unbalanced square-bracket annotation".into());
    }
    if quote {
        return Err("a quoted name does not end".into());
    }
    let rest = now.trim();
    if !rest.is_empty() {
        out.push(rest.to_string());
    }
    Ok(out)
}

/// The next name of `text` from byte `at`, as it stands, and where it ends.
fn word(text: &str, at: usize) -> (&str, usize) {
    let rest = &text[at..];
    let mut quote = rest.starts_with('\'');
    let mut doubled = false;
    for (i, c) in rest.char_indices().skip(usize::from(quote)) {
        if quote {
            if c == '\'' && !doubled {
                doubled = rest[i + 1..].starts_with('\'');
                quote = doubled;
            } else {
                doubled = false;
            }
        } else if c.is_whitespace() || "(),:;=\u{1}".contains(c) {
            return (&rest[..i], at + i);
        }
    }
    (rest, text.len())
}

fn unquoted(word: &str) -> String {
    match word.strip_prefix('\'').and_then(|w| w.strip_suffix('\'')) {
        Some(inner) => inner.replace("''", "'"),
        None => word.trim_matches('"').to_string(),
    }
}

/// Every tree of a Nexus file, as Newick with the names of the translate
/// table in it.
pub(crate) fn read_nexus(text: &str) -> std::result::Result<Vec<NexusTree>, String> {
    let mut names: HashMap<String, String> = HashMap::new();
    let mut out = Vec::new();
    for command in commands(text)? {
        let command = command.as_str();
        let (first, after) = word(command, 0);
        match first.to_ascii_lowercase().as_str() {
            // A new block has a translate table of its own.
            "begin" => names.clear(),
            "translate" => translate(&command[after..], &mut names)?,
            "tree" | "utree" => {
                let Some(equals) = command.find('=') else {
                    return Err("tree statement is missing '='".into());
                };
                let name = command[after..equals].trim().trim_start_matches('*').trim();
                let body = command[equals + 1..].trim();
                let rooted = if first.eq_ignore_ascii_case("utree") || body.contains("\u{1}U") {
                    Some(false)
                } else if body.contains("\u{1}R") {
                    Some(true)
                } else {
                    None
                };
                let body = body.replace("\u{1}R", "").replace("\u{1}U", "");
                if !body.contains('(') {
                    return Err("tree statement does not contain valid Newick".into());
                }
                out.push(NexusTree {
                    name: unquoted(name),
                    rooted,
                    newick: format!("{};", with_names(body.trim(), &names)),
                });
            }
            _ => {}
        }
    }
    if out.is_empty() {
        return Err("no tree statement found".into());
    }
    Ok(out)
}

fn translate(text: &str, names: &mut HashMap<String, String>) -> std::result::Result<(), String> {
    // Entries are split at the commas outside quoted names.
    let mut entries = Vec::new();
    let (mut start, mut at) = (0, 0);
    while at < text.len() {
        let (_, end) = word(text, at);
        if end == at {
            let c = text[at..].chars().next().unwrap_or(' ');
            at += c.len_utf8();
            if c == ',' {
                entries.push(&text[start..at - 1]);
                start = at;
            }
        } else {
            at = end;
        }
    }
    entries.push(&text[start..]);
    for entry in entries {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        let (key, after) = word(entry, 0);
        let value = entry[after..].trim();
        if value.is_empty() {
            return Err("malformed Translate entry".into());
        }
        names.insert(unquoted(key), unquoted(value));
    }
    Ok(())
}

/// Newick text with its tips looked up in `names`.
fn with_names(newick: &str, names: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(newick.len());
    let mut at = 0;
    let mut tip = false;
    while at < newick.len() {
        let c = newick[at..].chars().next().unwrap_or(' ');
        if c == '(' || c == ',' || c.is_whitespace() {
            tip = tip || !c.is_whitespace();
            out.push(c);
            at += c.len_utf8();
        } else if tip {
            let (name, end) = word(newick, at);
            match names.get(&unquoted(name)) {
                Some(long) => out.push_str(&quoted(long)),
                None => out.push_str(name),
            }
            tip = false;
            if end == at {
                out.push(c);
                at += c.len_utf8();
            } else {
                at = end;
            }
        } else {
            // The name of an inner node, or a length, stays as it is.
            let (name, end) = word(newick, at);
            out.push_str(name);
            at = end;
            if name.is_empty() {
                out.push(c);
                at += c.len_utf8();
            }
        }
    }
    out
}

fn to_nexus(args: &[Value]) -> Result<Value> {
    let func = "to_nexus";
    let options = options_arg(args, 1, func, &["translate", "rooted"])?;
    let translate = bool_option(&options, "translate", func)?.unwrap_or(true);
    let rooted = bool_option(&options, "rooted", func)?;
    let mut trees: Vec<(String, Option<bool>, Tree)> = Vec::new();
    let is_one = match &args[0] {
        Value::List(items) => {
            matches!(items.first(), Some(Value::Record(r)) if r.contains_key("children"))
        }
        Value::Record(_) | Value::Map(_) => false,
        _ => true,
    };
    if is_one {
        trees.push(("tree_1".into(), None, read_tree(&args[0], func)?));
    } else if let Value::Record(map) | Value::Map(map) = &args[0] {
        for (name, tree) in map.iter() {
            trees.push((name.clone(), None, read_tree(tree, func)?));
        }
    } else if let Value::List(items) = &args[0] {
        for (i, item) in items.iter().enumerate() {
            let usual = format!("tree_{}", i + 1);
            trees.push(match item {
                // What nexus_trees() gives.
                Value::Record(r) if r.contains_key("newick") => (
                    match r.get("name") {
                        Some(Value::Str(name)) if !name.is_empty() => name.to_string(),
                        _ => usual,
                    },
                    match r.get("rooted") {
                        Some(Value::Bool(b)) => Some(*b),
                        _ => None,
                    },
                    read_tree(&r["newick"], func)?,
                ),
                tree => (usual, None, read_tree(tree, func)?),
            });
        }
    }
    if trees.is_empty() {
        return Err(type_error(func, "there is no tree to write"));
    }
    let mut taxa: Vec<String> = Vec::new();
    let mut place: HashMap<String, usize> = HashMap::new();
    for (_, _, tree) in &trees {
        tree.tip_index().map_err(|e| type_error(func, e))?;
        for tip in tree.tips() {
            let name = &tree.nodes[tip].label;
            if !place.contains_key(name) {
                taxa.push(name.clone());
                place.insert(name.clone(), taxa.len());
            }
        }
    }
    let mut out = format!(
        "#NEXUS\n\nbegin taxa;\n  dimensions ntax={};\n  taxlabels\n",
        taxa.len()
    );
    for name in &taxa {
        out.push_str(&format!("    {}\n", quoted_nexus(name)));
    }
    out.push_str("  ;\nend;\n\nbegin trees;\n");
    if translate {
        let lines: Vec<String> = taxa
            .iter()
            .enumerate()
            .map(|(i, name)| format!("    {} {}", i + 1, quoted_nexus(name)))
            .collect();
        out.push_str(&format!("  translate\n{};\n", lines.join(",\n")));
    }
    for (name, own, tree) in &mut trees {
        if translate {
            for tip in tree.tips() {
                let label = &mut tree.nodes[tip].label;
                *label = place[label.as_str()].to_string();
            }
        }
        let mark = match rooted.or(*own).unwrap_or(true) {
            true => "[&R]",
            false => "[&U]",
        };
        out.push_str(&format!(
            "  tree {} = {mark} {}\n",
            quoted_nexus(name),
            tree.newick()
        ));
    }
    out.push_str("end;\n");
    Ok(Value::Str(out))
}
