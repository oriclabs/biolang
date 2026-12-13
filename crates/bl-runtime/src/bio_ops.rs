use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::matrix::Matrix;
use bl_core::value::RecordMap;
use bl_core::value::{Arity, Table, Value};

/// Returns the list of (name, arity) for bio ops builtins.
pub fn bio_ops_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("de_bruijn_graph", Arity::Exact(2)),
        ("reversal_distance", Arity::Exact(2)),
        ("sorting_reversals", Arity::Exact(2)),
        ("neighbor_joining", Arity::Range(1, 2)),
        ("to_newick", Arity::Exact(1)),
        ("umap", Arity::Range(2, 3)),
        ("tsne", Arity::Range(2, 3)),
        ("leiden", Arity::Range(1, 2)),
        ("diff_expr", Arity::Exact(2)),
    ]
}

/// Check if a name is a known bio_ops builtin.
pub fn is_bio_ops_builtin(name: &str) -> bool {
    matches!(
        name,
        "de_bruijn_graph"
            | "reversal_distance"
            | "sorting_reversals"
            | "neighbor_joining"
            | "to_newick"
            | "umap"
            | "tsne"
            | "leiden"
            | "diff_expr"
    )
}

/// Execute a bio ops builtin by name.
pub fn call_bio_ops_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "de_bruijn_graph" => builtin_de_bruijn_graph(args),
        "reversal_distance" => builtin_reversal_distance(args),
        "sorting_reversals" => builtin_sorting_reversals(args),
        "neighbor_joining" => builtin_neighbor_joining(args),
        "to_newick" => builtin_to_newick(args),
        "umap" => builtin_umap(args),
        "tsne" => builtin_tsne(args),
        "leiden" => builtin_leiden(args),
        "diff_expr" => builtin_diff_expr(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown bio_ops builtin: {name}"),
            None,
        )),
    }
}

fn builtin_de_bruijn_graph(args: Vec<Value>) -> Result<Value> {
    let sequences: Vec<String> = match &args[0] {
        Value::List(items) => items
            .iter()
            .map(|v| match v {
                Value::DNA(s) | Value::RNA(s) => Ok(s.data.clone()),
                Value::Str(s) => Ok(s.clone()),
                other => Err(BioLangError::type_error(
                    format!(
                        "de_bruijn_graph() requires List of DNA/Str, got {}",
                        other.type_of()
                    ),
                    None,
                )),
            })
            .collect::<Result<_>>()?,
        other => {
            return Err(BioLangError::type_error(
                format!("de_bruijn_graph() requires List, got {}", other.type_of()),
                None,
            ))
        }
    };
    let k = match &args[1] {
        Value::Int(n) => *n as usize,
        other => {
            return Err(BioLangError::type_error(
                format!("de_bruijn_graph() k must be Int, got {}", other.type_of()),
                None,
            ))
        }
    };

    let seq_refs: Vec<&str> = sequences.iter().map(|s| s.as_str()).collect();
    let (nodes, edges) = bl_core::bio_core::graph_ops::de_bruijn_graph(&seq_refs, k);

    let node_list: Vec<Value> = nodes
        .iter()
        .map(|n| Value::Str(n.sequence.clone()))
        .collect();

    let edge_list: Vec<Value> = edges
        .iter()
        .map(|e| {
            let mut rec = RecordMap::new();
            rec.insert("from".into(), Value::Str(e.from.clone()));
            rec.insert("to".into(), Value::Str(e.to.clone()));
            rec.insert("label".into(), Value::Str(e.label.clone()));
            Value::Record((rec).into())
        })
        .collect();

    let mut result = RecordMap::new();
    result.insert("nodes".into(), Value::List((node_list).into()));
    result.insert("edges".into(), Value::List((edge_list).into()));
    Ok(Value::Record((result).into()))
}

/// The distances between the sequences of an alignment.
#[cfg(feature = "native")]
fn alignment_distances(alignment: &Value, options: RecordMap) -> Result<Value> {
    bl_bio::call_bio_builtin(
        "distance_matrix",
        vec![alignment.clone(), Value::Record(options.into())],
    )
    .map_err(|mut e| {
        e.message = e
            .message
            .replacen("distance_matrix()", "neighbor_joining()", 1);
        e
    })
}

#[cfg(not(feature = "native"))]
fn alignment_distances(_: &Value, _: RecordMap) -> Result<Value> {
    Err(BioLangError::runtime(
        ErrorKind::IOError,
        "neighbor_joining() of an alignment needs the native build; give it a distance matrix",
        None,
    ))
}

fn builtin_neighbor_joining(args: Vec<Value>) -> Result<Value> {
    let func = "neighbor_joining";
    let options = crate::text_files::options_arg(&args, 1, func, &["model"])?;
    // An alignment: aligned sequences, or a record that has them.
    let is_alignment = match &args[0] {
        Value::Record(_) | Value::Table(_) => true,
        Value::List(items) => matches!(
            items.first(),
            Some(Value::Str(_) | Value::DNA(_) | Value::RNA(_) | Value::Protein(_))
        ),
        _ => false,
    };
    let input = if is_alignment {
        alignment_distances(&args[0], options)?
    } else if options.contains_key("model") {
        return Err(BioLangError::type_error(
            "neighbor_joining(): model is for an alignment; these are distances already",
            None,
        ));
    } else {
        args[0].clone()
    };
    let (distances, names) = match &input {
        Value::Matrix(m) => {
            let mut dists = Vec::with_capacity(m.nrow);
            for i in 0..m.nrow {
                dists.push(m.row(i));
            }
            (dists, m.row_names.clone())
        }
        Value::List(outer) => {
            let mut dists = Vec::new();
            for row_val in outer.iter() {
                match row_val {
                    Value::List(inner) => {
                        let row: Vec<f64> = inner
                            .iter()
                            .map(|v| match v {
                                Value::Float(f) => *f,
                                Value::Int(n) => *n as f64,
                                _ => 0.0,
                            })
                            .collect();
                        dists.push(row);
                    }
                    _ => return Err(BioLangError::type_error(
                        "neighbor_joining() requires an alignment, a Matrix or List[List[Float]]",
                        None,
                    )),
                }
            }
            (dists, None)
        }
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "neighbor_joining() requires an alignment, a Matrix or a List, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };

    for (i, row) in distances.iter().enumerate() {
        if let Some(j) = row.iter().position(|d| !d.is_finite()) {
            let name = |k: usize| match &names {
                Some(names) if k < names.len() => names[k].clone(),
                _ => format!("node_{k}"),
            };
            return Err(BioLangError::type_error(
                format!(
                    "neighbor_joining(): the distance between '{}' and '{}' is not a number{}",
                    name(i),
                    name(j),
                    if is_alignment {
                        ": they are too different for this model; leave one out, or use {model: \"p_distance\"}"
                    } else {
                        ""
                    }
                ),
                None,
            ));
        }
    }

    let tree = bl_core::bio_core::phylo_ops::neighbor_joining(&distances, names.as_deref());

    let nodes: Vec<Value> = tree
        .iter()
        .map(|n| {
            let mut rec = RecordMap::new();
            rec.insert("name".into(), Value::Str(n.name.clone()));
            rec.insert("distance".into(), Value::Float(n.distance));
            rec.insert(
                "children".into(),
                Value::List(
                    n.children
                        .iter()
                        .map(|&c| Value::Int(c as i64))
                        .collect::<Vec<_>>()
                        .into(),
                ),
            );
            Value::Record((rec).into())
        })
        .collect();

    Ok(Value::List((nodes).into()))
}

/// Write a tree as Newick text.
///
/// The tree is the node list `neighbor_joining` returns: records of
/// `{name, distance, children}` where `children` holds positions in the same
/// list and the last record is the root. Inner nodes are written without a
/// name, because theirs (`internal_4`, `root`) are bookkeeping, not taxa.
pub fn nodes_to_newick(tree: &Value) -> Result<String> {
    let bad_shape = || {
        BioLangError::type_error(
            "to_newick() requires the List of {name, distance, children} records that neighbor_joining() returns",
            None,
        )
    };
    let Value::List(items) = tree else {
        return Err(bad_shape());
    };
    if items.is_empty() {
        return Err(BioLangError::type_error(
            "to_newick() was given an empty tree",
            None,
        ));
    }

    struct Node {
        name: String,
        distance: f64,
        children: Vec<usize>,
    }
    let mut nodes = Vec::with_capacity(items.len());
    for item in items.iter() {
        let Value::Record(rec) = item else {
            return Err(bad_shape());
        };
        let name = match rec.get("name") {
            Some(Value::Str(s)) => s.clone(),
            _ => return Err(bad_shape()),
        };
        let distance = match rec.get("distance") {
            Some(Value::Float(f)) => *f,
            Some(Value::Int(n)) => *n as f64,
            _ => 0.0,
        };
        let mut children = Vec::new();
        if let Some(Value::List(list)) = rec.get("children") {
            for child in list.iter() {
                match child {
                    Value::Int(n) if *n >= 0 && (*n as usize) < items.len() => {
                        children.push(*n as usize)
                    }
                    Value::Int(n) => {
                        return Err(BioLangError::runtime(
                            ErrorKind::TypeError,
                            format!(
                            "to_newick(): node '{name}' names child {n}, but the tree has {} nodes",
                            items.len()
                        ),
                            None,
                        ))
                    }
                    _ => return Err(bad_shape()),
                }
            }
        }
        nodes.push(Node {
            name,
            distance,
            children,
        });
    }

    // Newick gives these characters a meaning, so a name cannot contain them.
    fn label(name: &str) -> String {
        name.chars()
            .map(|c| {
                if c.is_whitespace() || "()[]{}:;,'\"".contains(c) {
                    '_'
                } else {
                    c
                }
            })
            .collect()
    }
    fn length(distance: f64) -> String {
        let text = format!("{distance:.6}");
        let text = text.trim_end_matches('0').trim_end_matches('.');
        if text.is_empty() || text == "-" {
            "0".to_string()
        } else {
            text.to_string()
        }
    }
    fn write(
        nodes: &[Node],
        index: usize,
        is_root: bool,
        seen: &mut [bool],
        out: &mut String,
    ) -> Result<()> {
        if seen[index] {
            return Err(BioLangError::runtime(
                ErrorKind::TypeError,
                format!(
                    "to_newick(): node '{}' is reached more than once, so this is not a tree",
                    nodes[index].name
                ),
                None,
            ));
        }
        seen[index] = true;
        let node = &nodes[index];
        if node.children.is_empty() {
            out.push_str(&label(&node.name));
        } else {
            out.push('(');
            for (position, &child) in node.children.iter().enumerate() {
                if position > 0 {
                    out.push(',');
                }
                write(nodes, child, false, seen, out)?;
            }
            out.push(')');
        }
        if !is_root {
            out.push(':');
            out.push_str(&length(node.distance));
        }
        Ok(())
    }

    let mut out = String::new();
    let mut seen = vec![false; nodes.len()];
    write(&nodes, nodes.len() - 1, true, &mut seen, &mut out)?;
    out.push(';');
    Ok(out)
}

fn builtin_to_newick(args: Vec<Value>) -> Result<Value> {
    if matches!(&args[0], Value::List(_)) {
        return Ok(Value::Str(nodes_to_newick(&args[0])?));
    }
    #[cfg(feature = "builtins-genetics")]
    if matches!(&args[0], Value::Table(_) | Value::Str(_)) {
        let tree = crate::tree_ops::read_tree(&args[0], "to_newick")?;
        return Ok(Value::Str(tree.newick()));
    }
    Err(BioLangError::type_error(
        format!(
            "to_newick() requires the tree neighbor_joining() returns or the Table of nw_parse(), got {}",
            args[0].type_of()
        ),
        None,
    ))
}

fn matrix_from_value(val: &Value) -> Result<Vec<Vec<f64>>> {
    match val {
        Value::Matrix(m) => {
            let mut rows = Vec::with_capacity(m.nrow);
            for i in 0..m.nrow {
                rows.push(m.row(i));
            }
            Ok(rows)
        }
        Value::List(outer) => {
            let mut rows = Vec::new();
            for row_val in outer.iter() {
                match row_val {
                    Value::List(inner) => {
                        let row: Vec<f64> = inner
                            .iter()
                            .map(|v| match v {
                                Value::Float(f) => *f,
                                Value::Int(n) => *n as f64,
                                _ => 0.0,
                            })
                            .collect();
                        rows.push(row);
                    }
                    _ => {
                        return Err(BioLangError::type_error(
                            "Expected Matrix or List[List[Float]]",
                            None,
                        ))
                    }
                }
            }
            Ok(rows)
        }
        other => Err(BioLangError::type_error(
            format!("Expected Matrix or List, got {}", other.type_of()),
            None,
        )),
    }
}

fn extract_record_float(
    args: &[Value],
    idx: usize,
    key: &str,
    default: f64,
    func: &str,
) -> Result<f64> {
    match args.get(idx) {
        Some(Value::Record(map)) => crate::arguments::number_or(map.get(key), default, func, key),
        _ => Ok(default),
    }
}

fn extract_record_usize(
    args: &[Value],
    idx: usize,
    key: &str,
    default: usize,
    func: &str,
) -> Result<usize> {
    match args.get(idx) {
        Some(Value::Record(map)) => crate::arguments::whole_or(map.get(key), default, func, key),
        _ => Ok(default),
    }
}

fn extract_record_string(args: &[Value], idx: usize, key: &str, default: &str) -> String {
    if let Some(Value::Record(map)) = args.get(idx) {
        if let Some(Value::Str(value)) = map.get(key) {
            return value.clone();
        }
    }
    default.to_string()
}

fn builtin_umap(args: Vec<Value>) -> Result<Value> {
    let data = matrix_from_value(&args[0])?;
    let n_components = match &args[1] {
        Value::Int(n) => *n as usize,
        other => {
            return Err(BioLangError::type_error(
                format!("umap() n_components must be Int, got {}", other.type_of()),
                None,
            ))
        }
    };
    let n_neighbors = extract_record_usize(&args, 2, "n_neighbors", 15, "umap")?;
    let n_epochs = extract_record_usize(&args, 2, "n_epochs", 200, "umap")?;
    let min_dist = extract_record_float(&args, 2, "min_dist", 0.1, "umap")?;
    let spread = extract_record_float(&args, 2, "spread", 1.0, "umap")?;
    let seed = match args.get(2) {
        Some(Value::Record(map)) => {
            crate::arguments::whole_u64_or(map.get("seed"), 42, "umap", "seed")?
        }
        _ => 42,
    };
    let negative_sample_rate = extract_record_usize(&args, 2, "negative_sample_rate", 5, "umap")?;
    let metric = extract_record_string(&args, 2, "metric", "euclidean");

    let embeddings = bl_core::bio_core::dimreduce_ops::umap_configured(
        &data,
        n_components,
        n_neighbors,
        n_epochs,
        min_dist,
        spread,
        &metric,
        seed,
        negative_sample_rate,
    );

    let nrow = embeddings.len();
    let ncol = if nrow > 0 { embeddings[0].len() } else { 0 };
    let flat: Vec<f64> = embeddings.into_iter().flatten().collect();
    let m = Matrix::new(flat, nrow, ncol)
        .map_err(|e| BioLangError::runtime(ErrorKind::TypeError, &e, None))?;
    Ok(Value::Matrix(m.into()))
}

fn builtin_tsne(args: Vec<Value>) -> Result<Value> {
    let data = matrix_from_value(&args[0])?;
    let n_components = match &args[1] {
        Value::Int(n) => *n as usize,
        other => {
            return Err(BioLangError::type_error(
                format!("tsne() n_components must be Int, got {}", other.type_of()),
                None,
            ))
        }
    };
    let perplexity = extract_record_float(&args, 2, "perplexity", 30.0, "tsne")?;
    let n_iter = extract_record_usize(&args, 2, "n_iter", 1000, "tsne")?;
    let learning_rate = extract_record_float(&args, 2, "learning_rate", 200.0, "tsne")?;

    let embeddings = bl_core::bio_core::dimreduce_ops::tsne(
        &data,
        n_components,
        perplexity,
        n_iter,
        learning_rate,
    );

    let nrow = embeddings.len();
    let ncol = if nrow > 0 { embeddings[0].len() } else { 0 };
    let flat: Vec<f64> = embeddings.into_iter().flatten().collect();
    let m = Matrix::new(flat, nrow, ncol)
        .map_err(|e| BioLangError::runtime(ErrorKind::TypeError, &e, None))?;
    Ok(Value::Matrix(m.into()))
}

fn builtin_leiden(args: Vec<Value>) -> Result<Value> {
    let adj = matrix_from_value(&args[0])?;
    bl_core::bio_rows::same_width(&adj, "leiden")?;
    if adj.first().is_some_and(|row| row.len() != adj.len()) {
        return Err(BioLangError::type_error(
            format!(
                "leiden(): an adjacency matrix is square, got {} rows and {} columns",
                adj.len(),
                adj[0].len()
            ),
            None,
        ));
    }
    let resolution = crate::arguments::number_or(args.get(1), 1.0, "leiden", "resolution")?;

    let clusters = bl_core::bio_core::cluster_ops::leiden(&adj, resolution);
    Ok(Value::List(
        clusters
            .into_iter()
            .map(|c| Value::Int(c as i64))
            .collect::<Vec<_>>()
            .into(),
    ))
}

fn builtin_diff_expr(args: Vec<Value>) -> Result<Value> {
    // counts: Table or Matrix
    let (counts, gene_names) = match &args[0] {
        Value::Table(t) => {
            // One column names the genes and the rest are samples. The name
            // column is the one holding text; it is not assumed to be first,
            // because a table built from records orders its columns by name.
            let text_columns: Vec<usize> = (0..t.columns.len())
                .filter(|&column| {
                    t.rows
                        .iter()
                        .any(|row| matches!(row.get(column), Some(Value::Str(_))))
                })
                .collect();
            let name_column = match text_columns.as_slice() {
                // No text at all: the genes are numbers, in the column named
                // for them or else in the first.
                [] => t
                    .columns
                    .iter()
                    .position(|name| bl_core::bio_rows::names_identifiers(name))
                    .unwrap_or(0),
                [only] => *only,
                several => {
                    let names: Vec<&str> = several.iter().map(|&c| t.columns[c].as_str()).collect();
                    return Err(BioLangError::type_error(
                        format!(
                            "diff_expr() needs one gene-name column and numeric sample columns, \
                             but these columns all hold text: {}. Select the columns to compare first.",
                            names.join(", ")
                        ),
                        None,
                    ));
                }
            };
            let mut matrix = Vec::new();
            let mut names = Vec::new();
            for row in t.rows.iter() {
                let gene_name = row
                    .get(name_column)
                    .map(|v| format!("{v}"))
                    .unwrap_or_default();
                // A missing or non-numeric count is not a zero: counting it
                // as one would manufacture a difference between the groups.
                let vals: Vec<f64> = row
                    .iter()
                    .zip(t.columns.iter())
                    .enumerate()
                    .filter(|(column, _)| *column != name_column)
                    .map(|(_, (value, column))| match value {
                        Value::Float(f) => Ok(*f),
                        Value::Int(n) => Ok(*n as f64),
                        other => Err(BioLangError::type_error(
                            format!(
                                "diff_expr() needs a number for every sample, but gene \
                                 '{gene_name}' has {} in column '{column}'. Fill or drop \
                                 missing values first (fill_null, drop_null).",
                                other.type_of()
                            ),
                            None,
                        )),
                    })
                    .collect::<Result<_>>()?;
                names.push(gene_name);
                matrix.push(vals);
            }
            (matrix, Some(names))
        }
        Value::Matrix(m) => {
            let mut rows = Vec::with_capacity(m.nrow);
            for i in 0..m.nrow {
                rows.push(m.row(i));
            }
            (rows, m.row_names.clone())
        }
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "diff_expr() requires Table or Matrix, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };

    let groups: Vec<usize> = match &args[1] {
        Value::List(items) => items
            .iter()
            .map(|v| match v {
                Value::Int(n @ (0 | 1)) => Ok(*n as usize),
                // Labels from R and from CSV columns are often Floats.
                Value::Float(x) if *x == 0.0 || *x == 1.0 => Ok(*x as usize),
                Value::Int(n) => Err(BioLangError::type_error(
                    format!("diff_expr() compares two groups, labelled 0 and 1; got {n}"),
                    None,
                )),
                other => Err(BioLangError::type_error(
                    format!(
                        "diff_expr() groups must be List[Int], got {}",
                        other.type_of()
                    ),
                    None,
                )),
            })
            .collect::<Result<_>>()?,
        other => {
            return Err(BioLangError::type_error(
                format!("diff_expr() groups must be List, got {}", other.type_of()),
                None,
            ))
        }
    };

    if let Some(short) = counts.iter().position(|row| row.len() != groups.len()) {
        return Err(BioLangError::type_error(
            format!(
                "diff_expr() got {} group labels but row {} has {} sample values; \
                 give one label per sample column",
                groups.len(),
                short + 1,
                counts[short].len()
            ),
            None,
        ));
    }

    let results =
        bl_core::bio_core::diffexpr_ops::diff_expr(&counts, &groups, gene_names.as_deref());

    let columns = vec![
        "gene".into(),
        "log2fc".into(),
        "pvalue".into(),
        "padj".into(),
        "mean_a".into(),
        "mean_b".into(),
    ];
    let rows: Vec<Vec<Value>> = results
        .into_iter()
        .map(|r| {
            vec![
                Value::Str(r.gene),
                Value::Float(r.log2fc),
                Value::Float(r.pvalue),
                Value::Float(r.padj),
                Value::Float(r.mean_a),
                Value::Float(r.mean_b),
            ]
        })
        .collect();

    Ok(Value::Table(Table::new(columns, rows)))
}

// ── Reversal distance ────────────────────────────────────────────────
//
// Chromosomes rearrange by reversal, so the fewest reversals separating two
// gene orders measures how far two genomes have drifted. Unlike the 2-break
// distance there is no useful closed form at this size, so it is searched for —
// which is why the search lives in Rust: ten elements give 45 reversals and 3.6
// million reachable orders.

fn read_permutation(value: &Value, func: &str) -> Result<Vec<u8>> {
    let items = match value {
        Value::List(items) => items,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "{func}() requires a list of positive integers, got {}",
                    other.type_of()
                ),
                None,
            ));
        }
    };
    let values: Vec<u8> = items
        .iter()
        .map(|item| match item {
            Value::Int(n) if *n >= 1 && *n <= 255 => Ok(*n as u8),
            Value::Int(n) => Err(BioLangError::type_error(
                format!("{func}(): {n} is outside the range this supports (1..255)"),
                None,
            )),
            other => Err(BioLangError::type_error(
                format!(
                    "{func}() permutations hold integers, got {}",
                    other.type_of()
                ),
                None,
            )),
        })
        .collect::<Result<_>>()?;

    // A permutation, not merely a list: a repeated or missing value would make
    // the relabelling below meaningless rather than merely wrong.
    let mut seen = values.clone();
    seen.sort_unstable();
    seen.dedup();
    if seen.len() != values.len() {
        return Err(BioLangError::type_error(
            format!("{func}() needs a permutation — a value is repeated"),
            None,
        ));
    }
    Ok(values)
}

fn both_permutations(args: &[Value], func: &str) -> Result<(Vec<u8>, Vec<u8>)> {
    let source = read_permutation(&args[0], func)?;
    let target = read_permutation(&args[1], func)?;
    if source.len() != target.len() {
        return Err(BioLangError::type_error(
            format!(
                "{func}(): the permutations are {} and {} long — they have to match",
                source.len(),
                target.len()
            ),
            None,
        ));
    }
    Ok((source, target))
}

/// `reversal_distance(source, target)` — the fewest reversals taking one
/// permutation to the other.
fn builtin_reversal_distance(args: Vec<Value>) -> Result<Value> {
    let (source, target) = both_permutations(&args, "reversal_distance")?;
    bl_core::bio_core::reversal::reversal_distance(&source, &target)
        .map(|d| Value::Int(d as i64))
        .ok_or_else(|| {
            BioLangError::type_error(
                "reversal_distance(): the two must be permutations of the same values",
                None,
            )
        })
}

/// `sorting_reversals(source, target)` — one shortest sequence of reversals, as
/// 1-based inclusive `[from, to]` pairs.
///
/// 1-based because that is how the intervals are written in the literature and
/// in the problems that ask for them; the core works 0-based.
fn builtin_sorting_reversals(args: Vec<Value>) -> Result<Value> {
    let (source, target) = both_permutations(&args, "sorting_reversals")?;
    let steps =
        bl_core::bio_core::reversal::sorting_reversals(&source, &target).ok_or_else(|| {
            BioLangError::type_error(
                "sorting_reversals(): the two must be permutations of the same values",
                None,
            )
        })?;
    let listed: Vec<Value> = steps
        .into_iter()
        .map(|(from, to)| {
            Value::List(vec![Value::Int(from as i64 + 1), Value::Int(to as i64 + 1)].into())
        })
        .collect();
    Ok(Value::List(listed.into()))
}

#[cfg(test)]
mod reversal_tests {
    use super::*;

    fn permutation(values: &[i64]) -> Value {
        Value::List(
            values
                .iter()
                .map(|v| Value::Int(*v))
                .collect::<Vec<_>>()
                .into(),
        )
    }

    #[test]
    fn the_published_rear_distances() {
        let cases: [(&[i64], &[i64], i64); 3] = [
            (
                &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
                &[3, 1, 5, 2, 7, 4, 9, 6, 10, 8],
                9,
            ),
            (
                &[3, 10, 8, 2, 5, 4, 7, 1, 6, 9],
                &[5, 2, 3, 1, 7, 4, 10, 8, 6, 9],
                4,
            ),
            (
                &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
                &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
                0,
            ),
        ];
        for (source, target, expected) in cases {
            let got =
                builtin_reversal_distance(vec![permutation(source), permutation(target)]).unwrap();
            assert_eq!(got, Value::Int(expected), "{source:?} -> {target:?}");
        }
    }

    #[test]
    fn the_reversals_returned_actually_sort() {
        let source = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10];
        let target = [1, 8, 9, 3, 2, 7, 6, 5, 4, 10];
        let steps =
            builtin_sorting_reversals(vec![permutation(&source), permutation(&target)]).unwrap();
        let mut current: Vec<i64> = source.to_vec();
        match steps {
            Value::List(items) => {
                assert_eq!(items.len(), 2, "the sample needs two reversals");
                for step in items.iter() {
                    match step {
                        Value::List(pair) => match (&pair[0], &pair[1]) {
                            (Value::Int(from), Value::Int(to)) => {
                                // 1-based inclusive.
                                current[(*from as usize - 1)..*to as usize].reverse();
                            }
                            other => panic!("expected two ints, got {other:?}"),
                        },
                        other => panic!("expected a pair, got {other:?}"),
                    }
                }
            }
            other => panic!("expected a list, got {other:?}"),
        }
        assert_eq!(current, target.to_vec());
    }

    #[test]
    fn a_repeated_value_is_not_a_permutation() {
        let error =
            builtin_reversal_distance(vec![permutation(&[1, 1, 2]), permutation(&[1, 2, 3])])
                .expect_err("not a permutation");
        assert!(error.to_string().contains("repeated"), "{error}");
    }

    #[test]
    fn mismatched_lengths_are_reported() {
        let error = builtin_reversal_distance(vec![permutation(&[1, 2, 3]), permutation(&[1, 2])])
            .expect_err("different lengths");
        assert!(error.to_string().contains("have to match"), "{error}");
    }
}

#[cfg(test)]
mod newick_tests {
    use super::*;

    fn node(name: &str, distance: f64, children: &[i64]) -> Value {
        let mut rec = RecordMap::new();
        rec.insert("name".into(), Value::Str(name.into()));
        rec.insert("distance".into(), Value::Float(distance));
        rec.insert(
            "children".into(),
            Value::List(
                children
                    .iter()
                    .map(|&c| Value::Int(c))
                    .collect::<Vec<_>>()
                    .into(),
            ),
        );
        Value::Record(rec.into())
    }

    fn newick(nodes: Vec<Value>) -> Result<String> {
        match call_bio_ops_builtin("to_newick", vec![Value::List(nodes.into())])? {
            Value::Str(s) => Ok(s),
            other => panic!("expected Str, got {other:?}"),
        }
    }

    #[test]
    fn writes_leaves_with_branch_lengths_and_leaves_inner_nodes_unnamed() {
        let text = newick(vec![
            node("taxonA", 0.1, &[]),
            node("taxonB", 0.2, &[]),
            node("taxonC", 0.35, &[]),
            node("internal_3", 0.05, &[0, 1]),
            node("root", 0.0, &[3, 2]),
        ])
        .unwrap();
        assert_eq!(text, "((taxonA:0.1,taxonB:0.2):0.05,taxonC:0.35);");
    }

    #[test]
    fn replaces_characters_that_newick_reserves() {
        let text = newick(vec![
            node("E. coli (K-12)", 1.0, &[]),
            node("b:c", 1.0, &[]),
            node("root", 0.0, &[0, 1]),
        ])
        .unwrap();
        assert_eq!(text, "(E._coli__K-12_:1,b_c:1);");
    }

    #[test]
    fn rejects_a_child_index_that_points_nowhere() {
        let error = newick(vec![node("a", 1.0, &[]), node("root", 0.0, &[0, 7])]).unwrap_err();
        assert!(format!("{error}").contains("child 7"), "{error}");
    }

    #[test]
    fn rejects_a_tree_that_loops_back_on_itself() {
        let error = newick(vec![node("a", 1.0, &[1]), node("root", 0.0, &[0])]).unwrap_err();
        assert!(format!("{error}").contains("more than once"), "{error}");
    }

    // Issue #31: distance matrix -> neighbor_joining -> phylo_tree had no way
    // through, because phylo_tree only read Newick text.
    #[test]
    fn a_neighbor_joining_tree_can_be_drawn() {
        let row = |values: &[f64]| {
            Value::List(
                values
                    .iter()
                    .map(|&v| Value::Float(v))
                    .collect::<Vec<_>>()
                    .into(),
            )
        };
        let distances = Value::List(
            vec![
                row(&[0.0, 0.3, 0.5, 0.6]),
                row(&[0.3, 0.0, 0.6, 0.5]),
                row(&[0.5, 0.6, 0.0, 0.9]),
                row(&[0.6, 0.5, 0.9, 0.0]),
            ]
            .into(),
        );
        let tree = call_bio_ops_builtin("neighbor_joining", vec![distances]).unwrap();

        let text = match call_bio_ops_builtin("to_newick", vec![tree.clone()]).unwrap() {
            Value::Str(s) => s,
            other => panic!("expected Str, got {other:?}"),
        };
        assert!(text.ends_with(';'));
        for leaf in ["node_0", "node_1", "node_2", "node_3"] {
            assert!(text.contains(leaf), "{leaf} missing from {text}");
        }

        // phylo_tree takes the node list as it is, with no conversion step.
        let drawn = crate::bio_plots::call_bio_plots_builtin("phylo_tree", vec![tree]).unwrap();
        match drawn {
            Value::Str(svg) => assert!(
                svg.contains("node_2"),
                "leaf label missing from the drawing"
            ),
            other => panic!("expected an SVG Str, got {other:?}"),
        }
    }
}
