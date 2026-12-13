//! Phylogenetics builtins.
//!
//! Functions: nw_parse, nexus_tree, tree_leaves, tree_mrca,
//! patristic_distance, nw_to_distance_matrix, upgma.

use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::{Arity, Table, Value};
use std::collections::HashMap;

// ── Registry ─────────────────────────────────────────────────────────

pub fn phylo_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("nw_parse", Arity::Exact(1)),
        ("nexus_tree", Arity::Exact(1)),
        ("tree_leaves", Arity::Exact(1)),
        ("tree_mrca", Arity::Exact(2)),
        ("patristic_distance", Arity::Exact(3)),
        ("nw_to_distance_matrix", Arity::Exact(1)),
        ("upgma", Arity::Exact(2)),
    ]
}

pub fn is_phylo_builtin(name: &str) -> bool {
    matches!(
        name,
        "nw_parse"
            | "nexus_tree"
            | "tree_leaves"
            | "tree_mrca"
            | "patristic_distance"
            | "nw_to_distance_matrix"
            | "upgma"
    )
}

pub fn call_phylo_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "nw_parse" => builtin_nw_parse(args),
        "nexus_tree" => builtin_nexus_tree(args),
        "tree_leaves" => builtin_tree_leaves(args),
        "tree_mrca" => builtin_tree_mrca(args),
        "patristic_distance" => builtin_patristic_distance(args),
        "nw_to_distance_matrix" => builtin_nw_to_distance_matrix(args),
        "upgma" => builtin_upgma(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown phylo builtin '{name}'"),
            None,
        )),
    }
}

// ── Tree node ────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub(crate) struct Node {
    pub(crate) id: i64,
    pub(crate) parent: i64, // -1 = root
    pub(crate) label: String,
    pub(crate) branch_length: f64,
}

// ── Newick parser ────────────────────────────────────────────────────

pub(crate) fn parse_newick(s: &str) -> Result<Vec<Node>> {
    let s = s.trim().trim_end_matches(';');
    // Drop [comments] and the white space around tokens; keep the inside of
    // 'quoted labels' as written.
    let mut cleaned = String::new();
    let mut in_quote = false;
    let mut in_comment = false;
    let mut text = s.chars().peekable();
    while let Some(ch) = text.next() {
        if in_quote {
            if ch == '\'' {
                // Two quotes inside a quoted label stand for one.
                if text.next_if_eq(&'\'').is_some() {
                    cleaned.push('\'');
                } else {
                    in_quote = false;
                }
            } else {
                // Punctuation inside a quoted label must not be read as tree
                // structure; swap it for a private-use stand-in for now.
                cleaned.push(match ch {
                    '(' => '\u{E000}',
                    ')' => '\u{E001}',
                    ',' => '\u{E002}',
                    ':' => '\u{E003}',
                    ';' => '\u{E004}',
                    other => other,
                });
            }
        } else if in_comment {
            if ch == ']' {
                in_comment = false;
            }
        } else if ch == '\'' && cleaned.chars().last().is_none_or(|c| "(),".contains(c)) {
            // Only at the start of a name; that of O'Brien is a letter.
            in_quote = true;
        } else if ch == '[' {
            in_comment = true;
        } else if !ch.is_whitespace() {
            cleaned.push(ch);
        }
    }
    if in_quote {
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "nw_parse(): a quoted name does not end",
            None,
        ));
    }
    let unbalanced = || {
        BioLangError::runtime(
            ErrorKind::TypeError,
            "nw_parse(): unbalanced parentheses".to_string(),
            None,
        )
    };
    if cleaned.matches('(').count() != cleaned.matches(')').count() {
        return Err(unbalanced());
    }
    let chars: Vec<char> = cleaned.chars().collect();
    let mut nodes: Vec<Node> = Vec::new();
    let mut id_counter: i64 = 0;
    let mut stack: Vec<i64> = Vec::new(); // parent stack

    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '(' => {
                // New internal node — push placeholder; will be filled when we see ')'
                let id = id_counter;
                id_counter += 1;
                let parent = stack.last().copied().unwrap_or(-1);
                nodes.push(Node {
                    id,
                    parent,
                    label: String::new(),
                    branch_length: 0.0,
                });
                stack.push(id);
                i += 1;
            }
            ')' => {
                // Close current group; parse optional label and branch length
                i += 1;
                let (label, bl, consumed) = parse_label_and_bl(&chars, i)?;
                i += consumed;
                let node_id = stack.pop().ok_or_else(|| {
                    BioLangError::runtime(
                        ErrorKind::TypeError,
                        "nw_parse(): unbalanced parentheses".to_string(),
                        None,
                    )
                })?;
                // Update the internal node we created when we saw '('
                if let Some(n) = nodes.get_mut(node_id as usize) {
                    n.label = label;
                    n.branch_length = bl;
                }
            }
            ',' => {
                i += 1;
            }
            _ => {
                // Leaf: parse label and branch length
                let (label, bl, consumed) = parse_label_and_bl(&chars, i)?;
                i += consumed;
                let parent = stack.last().copied().unwrap_or(-1);
                nodes.push(Node {
                    id: id_counter,
                    parent,
                    label,
                    branch_length: bl,
                });
                id_counter += 1;
            }
        }
    }
    Ok(nodes)
}

/// Parse `label:branch_length` starting at position i; return (label, bl, chars_consumed).
fn parse_label_and_bl(chars: &[char], start: usize) -> Result<(String, f64, usize)> {
    let mut i = start;
    let mut label = String::new();
    // Read label (stops at : , ) ( whitespace)
    while i < chars.len() && !matches!(chars[i], ':' | ',' | ')' | '(' | ';') {
        label.push(chars[i]);
        i += 1;
    }
    let mut bl = 0.0f64;
    if i < chars.len() && chars[i] == ':' {
        i += 1;
        let mut bl_str = String::new();
        while i < chars.len() && !matches!(chars[i], ',' | ')' | '(' | ';') {
            bl_str.push(chars[i]);
            i += 1;
        }
        if !bl_str.is_empty() {
            bl = bl_str
                .parse()
                .ok()
                .filter(|length: &f64| length.is_finite())
                .ok_or_else(|| {
                    BioLangError::type_error(
                        format!("nw_parse(): the branch length '{bl_str}' is not a number"),
                        None,
                    )
                })?;
        }
    }
    let label: String = label
        .trim()
        .chars()
        .map(|ch| match ch {
            '\u{E000}' => '(',
            '\u{E001}' => ')',
            '\u{E002}' => ',',
            '\u{E003}' => ':',
            '\u{E004}' => ';',
            other => other,
        })
        .collect();
    Ok((label, bl, i - start))
}

pub(crate) fn nodes_to_table(nodes: &[Node]) -> Value {
    let columns = ["node", "parent", "label", "branch_length"]
        .iter()
        .map(|s| s.to_string())
        .collect::<Vec<_>>();
    let rows = nodes
        .iter()
        .map(|n| {
            vec![
                Value::Int(n.id),
                Value::Int(n.parent),
                Value::Str(n.label.clone()),
                Value::Float(n.branch_length),
            ]
        })
        .collect();
    Value::Table(Table::new(columns, rows))
}

fn table_to_nodes(table: &Table) -> Result<Vec<Node>> {
    let id_col = col_index(table, "node", "tree")?;
    let parent_col = col_index(table, "parent", "tree")?;
    let label_col = col_index(table, "label", "tree")?;
    let bl_col = col_index(table, "branch_length", "tree")?;

    table
        .rows
        .iter()
        .map(|row| {
            let id = match &row[id_col] {
                Value::Int(n) => *n,
                _ => 0,
            };
            let parent = match &row[parent_col] {
                Value::Int(n) => *n,
                _ => -1,
            };
            let label = match &row[label_col] {
                Value::Str(s) => s.clone(),
                _ => String::new(),
            };
            let bl = match &row[bl_col] {
                Value::Float(f) => *f,
                Value::Int(n) => *n as f64,
                _ => 0.0,
            };
            Ok(Node {
                id,
                parent,
                label,
                branch_length: bl,
            })
        })
        .collect()
}

fn col_index(table: &Table, name: &str, func: &str) -> Result<usize> {
    table.columns.iter().position(|c| c == name).ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::NameError,
            format!("{func}(): column '{name}' not found"),
            None,
        )
    })
}

fn require_table<'a>(val: &'a Value, func: &str) -> Result<&'a Table> {
    match val {
        Value::Table(t) => Ok(t),
        _ => Err(BioLangError::type_error(
            format!("{func}() requires Table"),
            None,
        )),
    }
}

fn require_str<'a>(val: &'a Value, func: &str) -> Result<&'a str> {
    match val {
        Value::Str(s) => Ok(s.as_str()),
        _ => Err(BioLangError::type_error(
            format!("{func}() requires Str"),
            None,
        )),
    }
}

// ── nw_parse ─────────────────────────────────────────────────────────

fn builtin_nw_parse(args: Vec<Value>) -> Result<Value> {
    let s = require_str(&args[0], "nw_parse")?;
    let nodes = parse_newick(s)?;
    Ok(nodes_to_table(&nodes))
}

// ── nexus_tree ──────────────────────────────────────────────────────

/// The first tree of a Nexus/BEAST text document as ordinary Newick.
/// Translation-table tip identifiers are expanded and square-bracket
/// annotations are deliberately removed. The original Nexus text remains the
/// authoritative source for posterior support, rates, node heights, and other
/// specialist metadata.
fn builtin_nexus_tree(args: Vec<Value>) -> Result<Value> {
    let source = require_str(&args[0], "nexus_tree")?;
    let mut trees = crate::tree_ops::read_nexus(source).map_err(|message| {
        BioLangError::runtime(
            ErrorKind::TypeError,
            format!("nexus_tree(): {message}"),
            None,
        )
    })?;
    Ok(Value::Str(trees.swap_remove(0).newick))
}

// ── tree_leaves ──────────────────────────────────────────────────────

fn builtin_tree_leaves(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "tree_leaves")?;
    let nodes = table_to_nodes(table)?;

    // Leaves = nodes that are not the parent of any other node
    let parent_ids: std::collections::HashSet<i64> = nodes.iter().map(|n| n.parent).collect();
    let leaves: Vec<Value> = nodes
        .iter()
        .filter(|n| !parent_ids.contains(&n.id) && !n.label.is_empty())
        .map(|n| Value::Str(n.label.clone()))
        .collect();

    Ok(Value::List((leaves).into()))
}

// ── tree_mrca ──────────────────────────────────────────────────────

/// Return the ape/ggtree-compatible node number for the most recent common
/// ancestor of two or more named tips. Tips are numbered 1..N in Newick order;
/// internal nodes are numbered N+1.. in preorder, matching the convention used
/// by the BDSR ggtree chapter and by `geom_cladelabel(node=...)`.
fn builtin_tree_mrca(args: Vec<Value>) -> Result<Value> {
    let table = require_table(&args[0], "tree_mrca")?;
    let Value::List(values) = &args[1] else {
        return Err(BioLangError::type_error(
            "tree_mrca() requires a List of tip labels",
            None,
        ));
    };
    if values.len() < 2 {
        return Err(BioLangError::type_error(
            "tree_mrca() requires at least two tip labels",
            None,
        ));
    }
    let nodes = table_to_nodes(table)?;
    let id_map: HashMap<i64, &Node> = nodes.iter().map(|node| (node.id, node)).collect();
    let label_map: HashMap<&str, i64> = nodes
        .iter()
        .filter(|node| !node.label.is_empty())
        .map(|node| (node.label.as_str(), node.id))
        .collect();
    let targets = values
        .iter()
        .map(|value| {
            let label = value.as_str().ok_or_else(|| {
                BioLangError::type_error("tree_mrca() tip labels must be strings", None)
            })?;
            label_map.get(label).copied().ok_or_else(|| {
                BioLangError::runtime(
                    ErrorKind::NameError,
                    format!("tree_mrca(): label '{label}' not found"),
                    None,
                )
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let ancestor_path = |start: i64| {
        let mut path = Vec::new();
        let mut current = start;
        loop {
            path.push(current);
            let Some(node) = id_map.get(&current) else {
                break;
            };
            if node.parent < 0 {
                break;
            }
            current = node.parent;
        }
        path
    };
    let other_paths = targets
        .iter()
        .skip(1)
        .map(|&target| {
            ancestor_path(target)
                .into_iter()
                .collect::<std::collections::HashSet<_>>()
        })
        .collect::<Vec<_>>();
    let current_mrca = ancestor_path(targets[0])
        .into_iter()
        .find(|candidate| other_paths.iter().all(|path| path.contains(candidate)))
        .ok_or_else(|| {
            BioLangError::runtime(
                ErrorKind::TypeError,
                "tree_mrca(): tips do not share a root",
                None,
            )
        })?;

    let parent_ids = nodes
        .iter()
        .filter_map(|node| (node.parent >= 0).then_some(node.parent))
        .collect::<std::collections::HashSet<_>>();
    let leaf_count = nodes
        .iter()
        .filter(|node| !parent_ids.contains(&node.id))
        .count();
    let mut internal_ids = parent_ids.into_iter().collect::<Vec<_>>();
    internal_ids.sort_unstable();
    let ggtree_node = internal_ids
        .iter()
        .position(|&id| id == current_mrca)
        .map(|index| leaf_count + 1 + index)
        .ok_or_else(|| {
            BioLangError::runtime(
                ErrorKind::TypeError,
                "tree_mrca(): common ancestor is not an internal node",
                None,
            )
        })?;
    Ok(Value::Int(ggtree_node as i64))
}

// ── patristic_distance ───────────────────────────────────────────────

fn builtin_patristic_distance(args: Vec<Value>) -> Result<Value> {
    let func = "patristic_distance";
    let tree = crate::tree_ops::read_tree(&args[0], func)?;
    let find = |label: &str| {
        // Inner nodes can be named too.
        tree.nodes
            .iter()
            .rposition(|n| !n.label.is_empty() && n.label == label)
            .ok_or_else(|| {
                BioLangError::runtime(
                    ErrorKind::NameError,
                    format!("{func}(): label '{label}' not found"),
                    None,
                )
            })
    };
    let a = find(require_str(&args[1], func)?)?;
    let b = find(require_str(&args[2], func)?)?;
    Ok(Value::Float(tree.distances_from(a)[b]))
}

// ── nw_to_distance_matrix ────────────────────────────────────────────

fn builtin_nw_to_distance_matrix(args: Vec<Value>) -> Result<Value> {
    let tree = crate::tree_ops::read_tree(&args[0], "nw_to_distance_matrix")?;
    let tips: Vec<usize> = tree
        .tips()
        .into_iter()
        .filter(|&t| !tree.nodes[t].label.is_empty())
        .collect();
    let rows = tips
        .iter()
        .map(|&a| {
            let from = tree.distances_from(a);
            tips.iter().map(|&b| Value::Float(from[b])).collect()
        })
        .collect();
    let names = tips.iter().map(|&t| tree.nodes[t].label.clone()).collect();
    Ok(Value::Table(Table::new(names, rows)))
}

// ── upgma ─────────────────────────────────────────────────────────────

fn builtin_upgma(args: Vec<Value>) -> Result<Value> {
    let labels = match &args[0] {
        Value::List(l) => l
            .iter()
            .map(|v| match v {
                Value::Str(s) => s.clone(),
                _ => v.to_string(),
            })
            .collect::<Vec<_>>(),
        _ => {
            return Err(BioLangError::type_error(
                "upgma() labels must be List<Str>",
                None,
            ))
        }
    };

    let dist_table = require_table(&args[1], "upgma")?;
    let n = labels.len();
    if n == 0 {
        return Ok(Value::Str("();".to_string()));
    }

    // Extract distance matrix from Table
    let mut dist: Vec<Vec<f64>> = dist_table
        .rows
        .iter()
        .map(|row| {
            row.iter()
                .map(|v| bl_core::bio_rows::known_number(v, "upgma"))
                .collect()
        })
        .collect::<Result<_>>()?;
    if dist.len() != n || dist.iter().any(|row| row.len() != n) {
        return Err(BioLangError::type_error(
            format!(
                "upgma() needs a distance from every label to every other: {n} labels, and a table of {} rows and {} columns",
                dist.len(),
                dist_table.columns.len()
            ),
            None,
        ));
    }

    // UPGMA: each cluster is represented by a Newick string and a size
    let mut clusters: Vec<String> = labels.to_vec();
    let mut sizes: Vec<usize> = vec![1; n];
    let mut active: Vec<usize> = (0..n).collect();
    // Height of each cluster above the tips. Leaves sit at zero; a merge places
    // the new node at half the distance between the clusters it joins, which is
    // what makes UPGMA's tips equidistant from the root.
    let mut heights: Vec<f64> = vec![0.0; n];

    while active.len() > 1 {
        // Find minimum distance pair
        let mut min_d = f64::INFINITY;
        let mut mi = 0usize;
        let mut mj = 1usize;
        for ii in 0..active.len() {
            for jj in (ii + 1)..active.len() {
                let a = active[ii];
                let b = active[jj];
                if dist[a][b] < min_d {
                    min_d = dist[a][b];
                    mi = ii;
                    mj = jj;
                }
            }
        }

        let a = active[mi];
        let b = active[mj];
        let half = min_d / 2.0;

        // New cluster label
        // Branch length is the rise from each child to the new node, not the
        // node height itself. This used to emit a literal ":0" for every branch
        // while computing `half` and then discarding it with `let _ = half`, so
        // every tree came back topologically correct and quantitatively empty -
        // useless to anything that reads branch lengths.
        let branch_a = (half - heights[a]).max(0.0);
        let branch_b = (half - heights[b]).max(0.0);
        let new_label = format!(
            "({}:{:.6},{}:{:.6})",
            clusters[a], branch_a, clusters[b], branch_b
        );
        let new_size = sizes[a] + sizes[b];

        // Update distances for merged cluster using UPGMA average
        for &k in &active {
            if k == a || k == b {
                continue;
            }
            let new_d =
                (dist[a][k] * sizes[a] as f64 + dist[b][k] * sizes[b] as f64) / new_size as f64;
            dist[a][k] = new_d;
            dist[k][a] = new_d;
        }

        clusters[a] = new_label;
        sizes[a] = new_size;
        heights[a] = half;

        // Remove b from active
        active.remove(mj);
    }

    let root = active[0];
    Ok(Value::Str(format!("{};", clusters[root])))
}
