use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::RecordMap;
use bl_core::value::{Arity, Table, Value};
use std::collections::{HashMap, HashSet, VecDeque};

pub fn graph_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("graph", Arity::Range(0, 1)),
        ("add_node", Arity::Range(2, 3)),
        ("add_edge", Arity::Range(3, 4)),
        ("remove_node", Arity::Exact(2)),
        ("remove_edge", Arity::Exact(3)),
        ("neighbors", Arity::Exact(2)),
        ("degree", Arity::Exact(2)),
        ("shortest_path", Arity::Exact(3)),
        ("connected_components", Arity::Exact(1)),
        ("eulerian_cycle", Arity::Range(1, 2)),
        ("eulerian_path", Arity::Exact(1)),
        ("nodes", Arity::Exact(1)),
        ("edges", Arity::Exact(1)),
        ("has_node", Arity::Exact(2)),
        ("has_edge", Arity::Exact(3)),
        ("subgraph", Arity::Exact(2)),
        ("node_attr", Arity::Exact(2)),
        ("node_count", Arity::Exact(1)),
        ("edge_count", Arity::Exact(1)),
        ("topological_sort", Arity::Exact(1)),
    ]
}

pub fn is_graph_builtin(name: &str) -> bool {
    matches!(
        name,
        "graph"
            | "add_node"
            | "add_edge"
            | "remove_node"
            | "remove_edge"
            | "neighbors"
            | "degree"
            | "shortest_path"
            | "connected_components"
            | "eulerian_cycle"
            | "eulerian_path"
            | "topological_sort"
            | "nodes"
            | "edges"
            | "has_node"
            | "has_edge"
            | "subgraph"
            | "node_attr"
            | "node_count"
            | "edge_count"
    )
}

pub fn call_graph_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "graph" => builtin_graph(args),
        "add_node" => builtin_add_node(args),
        "add_edge" => builtin_add_edge(args),
        "remove_node" => builtin_remove_node(args),
        "remove_edge" => builtin_remove_edge(args),
        "neighbors" => builtin_neighbors(args),
        "degree" => builtin_degree(args),
        "shortest_path" => builtin_shortest_path(args),
        "connected_components" => builtin_connected_components(args),
        "eulerian_cycle" => builtin_eulerian_cycle(args),
        "eulerian_path" => builtin_eulerian_path(args),
        "topological_sort" => builtin_topological_sort(args),
        "nodes" => builtin_nodes(args),
        "edges" => builtin_edges(args),
        "has_node" => builtin_has_node(args),
        "has_edge" => builtin_has_edge(args),
        "subgraph" => builtin_subgraph(args),
        "node_attr" => builtin_node_attr(args),
        "node_count" => builtin_node_count(args),
        "edge_count" => builtin_edge_count(args),
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown graph builtin '{name}'"),
            None,
        )),
    }
}

// Graph is stored as a Record with:
//   nodes: Map { node_id -> Record{attrs} }
//   edges: List [ Record{from, to, weight, attrs} ]
//   directed: Bool

fn extract_graph(val: &Value) -> Result<&RecordMap> {
    match val {
        Value::Record(map) | Value::Map(map) => {
            if map.contains_key("_graph") {
                Ok(map)
            } else {
                Err(BioLangError::type_error("expected a graph value", None))
            }
        }
        _ => Err(BioLangError::type_error(
            format!("expected graph, got {}", val.type_of()),
            None,
        )),
    }
}

fn get_nodes(g: &RecordMap) -> RecordMap {
    match g.get("nodes") {
        Some(Value::Map(m) | Value::Record(m)) => (m).as_ref().clone(),
        _ => RecordMap::new(),
    }
}

fn get_edges(g: &RecordMap) -> Vec<Value> {
    match g.get("edges") {
        Some(Value::List(v)) => (v).as_ref().clone(),
        _ => Vec::new(),
    }
}

fn is_directed(g: &RecordMap) -> bool {
    matches!(g.get("directed"), Some(Value::Bool(true)))
}

fn make_graph(nodes: RecordMap, edges: Vec<Value>, directed: bool) -> Value {
    let mut map = RecordMap::new();
    map.insert("_graph".into(), Value::Bool(true));
    map.insert("nodes".into(), Value::Map((nodes).into()));
    map.insert("edges".into(), Value::List((edges).into()));
    map.insert("directed".into(), Value::Bool(directed));
    Value::Record((map).into())
}

fn edge_endpoints(e: &Value) -> Option<(String, String)> {
    match e {
        Value::Record(m) | Value::Map(m) => {
            let from = m.get("from")?.as_str()?.to_string();
            let to = m.get("to")?.as_str()?.to_string();
            Some((from, to))
        }
        _ => None,
    }
}

/// graph() or graph({directed: true})
fn builtin_graph(args: Vec<Value>) -> Result<Value> {
    let directed = if !args.is_empty() {
        match &args[0] {
            Value::Record(m) | Value::Map(m) => {
                matches!(m.get("directed"), Some(Value::Bool(true)))
            }
            Value::Bool(b) => *b,
            _ => false,
        }
    } else {
        false
    };
    Ok(make_graph(RecordMap::new(), Vec::new(), directed))
}

/// add_node(g, id) or add_node(g, id, {attrs})
fn builtin_add_node(args: Vec<Value>) -> Result<Value> {
    let g = extract_graph(&args[0])?;
    let id = match &args[1] {
        Value::Str(s) => s.clone(),
        other => {
            return Err(BioLangError::type_error(
                format!("add_node() id must be Str, got {}", other.type_of()),
                None,
            ))
        }
    };
    let attrs = if args.len() > 2 {
        args[2].clone()
    } else {
        Value::Record(RecordMap::new().into())
    };
    let mut nodes = get_nodes(g);
    let edges = get_edges(g);
    let directed = is_directed(g);
    nodes.insert(id, attrs);
    Ok(make_graph(nodes, edges, directed))
}

/// add_edge(g, from, to) or add_edge(g, from, to, {weight: 1.0, ...})
fn builtin_add_edge(args: Vec<Value>) -> Result<Value> {
    let g = extract_graph(&args[0])?;
    let from = match &args[1] {
        Value::Str(s) => s.clone(),
        other => {
            return Err(BioLangError::type_error(
                format!("add_edge() from must be Str, got {}", other.type_of()),
                None,
            ))
        }
    };
    let to = match &args[2] {
        Value::Str(s) => s.clone(),
        other => {
            return Err(BioLangError::type_error(
                format!("add_edge() to must be Str, got {}", other.type_of()),
                None,
            ))
        }
    };
    let mut nodes = get_nodes(g);
    let mut edges = get_edges(g);
    let directed = is_directed(g);
    // Auto-add nodes if missing
    nodes
        .entry(from.clone())
        .or_insert(Value::Record(RecordMap::new().into()));
    nodes
        .entry(to.clone())
        .or_insert(Value::Record(RecordMap::new().into()));
    let mut edge_map = RecordMap::new();
    edge_map.insert("from".into(), Value::Str(from));
    edge_map.insert("to".into(), Value::Str(to));
    if args.len() > 3 {
        if let Value::Record(attrs) | Value::Map(attrs) = &args[3] {
            for (k, v) in attrs.iter() {
                edge_map.insert(k.clone(), v.clone());
            }
        }
    }
    edges.push(Value::Record(edge_map.into()));
    Ok(make_graph(nodes, edges, directed))
}

/// remove_node(g, id)
fn builtin_remove_node(args: Vec<Value>) -> Result<Value> {
    let g = extract_graph(&args[0])?;
    let id = match &args[1] {
        Value::Str(s) => s.as_str(),
        other => {
            return Err(BioLangError::type_error(
                format!("remove_node() id must be Str, got {}", other.type_of()),
                None,
            ))
        }
    };
    let mut nodes = get_nodes(g);
    let edges = get_edges(g);
    let directed = is_directed(g);
    nodes.shift_remove(id);
    let edges: Vec<Value> = edges
        .into_iter()
        .filter(|e| {
            edge_endpoints(e)
                .map(|(f, t)| f != id && t != id)
                .unwrap_or(true)
        })
        .collect();
    Ok(make_graph(nodes, edges, directed))
}

/// remove_edge(g, from, to)
fn builtin_remove_edge(args: Vec<Value>) -> Result<Value> {
    let g = extract_graph(&args[0])?;
    let from = match &args[1] {
        Value::Str(s) => s.as_str(),
        other => {
            return Err(BioLangError::type_error(
                format!("remove_edge() from must be Str, got {}", other.type_of()),
                None,
            ))
        }
    };
    let to = match &args[2] {
        Value::Str(s) => s.as_str(),
        other => {
            return Err(BioLangError::type_error(
                format!("remove_edge() to must be Str, got {}", other.type_of()),
                None,
            ))
        }
    };
    let nodes = get_nodes(g);
    let edges = get_edges(g);
    let directed = is_directed(g);
    let mut removed = false;
    let edges: Vec<Value> = edges
        .into_iter()
        .filter(|e| {
            if removed {
                return true;
            }
            if let Some((f, t)) = edge_endpoints(e) {
                if joins(&f, &t, from, to, directed) {
                    removed = true;
                    return false;
                }
            }
            true
        })
        .collect();
    Ok(make_graph(nodes, edges, directed))
}

/// Whether the edge f→t is the edge from→to; in an undirected graph, either
/// way round. has_edge and remove_edge read the edge only as it was added,
/// so in an undirected graph has_edge(g, "b", "a") was false after
/// add_edge(g, "a", "b").
fn joins(f: &str, t: &str, from: &str, to: &str, directed: bool) -> bool {
    (f == from && t == to) || (!directed && f == to && t == from)
}

/// neighbors(g, node_id) → List[Str]
fn builtin_neighbors(args: Vec<Value>) -> Result<Value> {
    let g = extract_graph(&args[0])?;
    let id = match &args[1] {
        Value::Str(s) => s.as_str(),
        other => {
            return Err(BioLangError::type_error(
                format!("neighbors() id must be Str, got {}", other.type_of()),
                None,
            ))
        }
    };
    let edges = get_edges(g);
    let directed = is_directed(g);
    let mut nbrs: Vec<String> = Vec::new();
    for e in &edges {
        if let Some((f, t)) = edge_endpoints(e) {
            if f == id {
                nbrs.push(t);
            } else if !directed && t == id {
                nbrs.push(f);
            }
        }
    }
    nbrs.sort();
    nbrs.dedup();
    Ok(Value::List(
        nbrs.into_iter().map(Value::Str).collect::<Vec<_>>().into(),
    ))
}

/// degree(g, node_id) → Int
fn builtin_degree(args: Vec<Value>) -> Result<Value> {
    let g = extract_graph(&args[0])?;
    let id = match &args[1] {
        Value::Str(s) => s.as_str(),
        other => {
            return Err(BioLangError::type_error(
                format!("degree() id must be Str, got {}", other.type_of()),
                None,
            ))
        }
    };
    let edges = get_edges(g);
    let directed = is_directed(g);
    let mut count = 0i64;
    for e in &edges {
        if let Some((f, t)) = edge_endpoints(e) {
            if f == id || (!directed && t == id) {
                count += 1;
            }
        }
    }
    Ok(Value::Int(count))
}

/// shortest_path(g, from, to) → List[Str] (BFS)
fn builtin_shortest_path(args: Vec<Value>) -> Result<Value> {
    let g = extract_graph(&args[0])?;
    let from = match &args[1] {
        Value::Str(s) => s.clone(),
        other => {
            return Err(BioLangError::type_error(
                format!("shortest_path() from must be Str, got {}", other.type_of()),
                None,
            ))
        }
    };
    let to = match &args[2] {
        Value::Str(s) => s.clone(),
        other => {
            return Err(BioLangError::type_error(
                format!("shortest_path() to must be Str, got {}", other.type_of()),
                None,
            ))
        }
    };
    let edges = get_edges(g);
    let directed = is_directed(g);

    // Build adjacency list
    let mut adj: HashMap<String, Vec<String>> = HashMap::new();
    for e in &edges {
        if let Some((f, t)) = edge_endpoints(e) {
            adj.entry(f.clone()).or_default().push(t.clone());
            if !directed {
                adj.entry(t).or_default().push(f);
            }
        }
    }

    // BFS
    let mut visited: HashSet<String> = HashSet::new();
    let mut queue: VecDeque<Vec<String>> = VecDeque::new();
    queue.push_back(vec![from.clone()]);
    visited.insert(from);

    while let Some(path) = queue.pop_front() {
        let current = path.last().unwrap();
        if *current == to {
            return Ok(Value::List(
                path.into_iter().map(Value::Str).collect::<Vec<_>>().into(),
            ));
        }
        if let Some(neighbors) = adj.get(current) {
            for nbr in neighbors {
                if !visited.contains(nbr) {
                    visited.insert(nbr.clone());
                    let mut new_path = path.clone();
                    new_path.push(nbr.clone());
                    queue.push_back(new_path);
                }
            }
        }
    }

    Ok(Value::Nil) // no path found
}

/// connected_components(g) → List[List[Str]]
fn builtin_connected_components(args: Vec<Value>) -> Result<Value> {
    let g = extract_graph(&args[0])?;
    let nodes = get_nodes(g);
    let edges = get_edges(g);

    let mut adj: HashMap<String, Vec<String>> = HashMap::new();
    for id in nodes.keys() {
        adj.entry(id.clone()).or_default();
    }
    for e in &edges {
        if let Some((f, t)) = edge_endpoints(e) {
            adj.entry(f.clone()).or_default().push(t.clone());
            adj.entry(t.clone()).or_default().push(f);
        }
    }

    let mut visited: HashSet<String> = HashSet::new();
    let mut components: Vec<Value> = Vec::new();

    for node in nodes.keys() {
        if visited.contains(node) {
            continue;
        }
        let mut component = Vec::new();
        let mut queue = VecDeque::new();
        queue.push_back(node.clone());
        visited.insert(node.clone());
        while let Some(current) = queue.pop_front() {
            component.push(Value::Str(current.clone()));
            if let Some(nbrs) = adj.get(&current) {
                for nbr in nbrs {
                    if !visited.contains(nbr) {
                        visited.insert(nbr.clone());
                        queue.push_back(nbr.clone());
                    }
                }
            }
        }
        components.push(Value::List((component).into()));
    }

    Ok(Value::List((components).into()))
}

/// nodes(g) → List[Str]
fn builtin_nodes(args: Vec<Value>) -> Result<Value> {
    let g = extract_graph(&args[0])?;
    let nodes = get_nodes(g);
    let mut ids: Vec<String> = nodes.keys().cloned().collect();
    ids.sort();
    Ok(Value::List(
        ids.into_iter().map(Value::Str).collect::<Vec<_>>().into(),
    ))
}

/// edges(g) → Table{from, to, weight}
fn builtin_edges(args: Vec<Value>) -> Result<Value> {
    let g = extract_graph(&args[0])?;
    let edges = get_edges(g);
    let cols = vec!["from".into(), "to".into(), "weight".into()];
    let mut rows = Vec::new();
    for e in &edges {
        if let Some((f, t)) = edge_endpoints(e) {
            let w = match e {
                Value::Record(m) | Value::Map(m) => match m.get("weight") {
                    Some(Value::Float(f)) => Value::Float(*f),
                    Some(Value::Int(i)) => Value::Int(*i),
                    _ => Value::Float(1.0),
                },
                _ => Value::Float(1.0),
            };
            rows.push(vec![Value::Str(f), Value::Str(t), w]);
        }
    }
    Ok(Value::Table(Table::new(cols, rows)))
}

/// node_count(g) → Int
fn builtin_node_count(args: Vec<Value>) -> Result<Value> {
    let g = extract_graph(&args[0])?;
    let nodes = get_nodes(g);
    Ok(Value::Int(nodes.len() as i64))
}

/// edge_count(g) → Int
fn builtin_edge_count(args: Vec<Value>) -> Result<Value> {
    let g = extract_graph(&args[0])?;
    let edges = get_edges(g);
    Ok(Value::Int(edges.len() as i64))
}

/// has_node(g, id) → Bool
fn builtin_has_node(args: Vec<Value>) -> Result<Value> {
    let g = extract_graph(&args[0])?;
    let id = match &args[1] {
        Value::Str(s) => s.as_str(),
        other => {
            return Err(BioLangError::type_error(
                format!("has_node() id must be Str, got {}", other.type_of()),
                None,
            ))
        }
    };
    let nodes = get_nodes(g);
    Ok(Value::Bool(nodes.contains_key(id)))
}

/// has_edge(g, from, to) → Bool
fn builtin_has_edge(args: Vec<Value>) -> Result<Value> {
    let g = extract_graph(&args[0])?;
    let from = match &args[1] {
        Value::Str(s) => s.as_str(),
        other => {
            return Err(BioLangError::type_error(
                format!("has_edge() from must be Str, got {}", other.type_of()),
                None,
            ))
        }
    };
    let to = match &args[2] {
        Value::Str(s) => s.as_str(),
        other => {
            return Err(BioLangError::type_error(
                format!("has_edge() to must be Str, got {}", other.type_of()),
                None,
            ))
        }
    };
    let edges = get_edges(g);
    let directed = is_directed(g);
    let found = edges.iter().any(|e| {
        edge_endpoints(e)
            .map(|(f, t)| joins(&f, &t, from, to, directed))
            .unwrap_or(false)
    });
    Ok(Value::Bool(found))
}

/// subgraph(g, node_ids) → Graph (induced subgraph)
fn builtin_subgraph(args: Vec<Value>) -> Result<Value> {
    let g = extract_graph(&args[0])?;
    let keep: HashSet<String> = match &args[1] {
        Value::List(items) => items
            .iter()
            .filter_map(|v| v.as_str().map(|s| s.to_string()))
            .collect(),
        _ => {
            return Err(BioLangError::type_error(
                "subgraph() second arg must be List of Str",
                None,
            ))
        }
    };
    let nodes = get_nodes(g);
    let edges = get_edges(g);
    let directed = is_directed(g);
    let sub_nodes: RecordMap = nodes
        .into_iter()
        .filter(|(k, _)| keep.contains(k))
        .collect();
    let sub_edges: Vec<Value> = edges
        .into_iter()
        .filter(|e| {
            edge_endpoints(e)
                .map(|(f, t)| keep.contains(&f) && keep.contains(&t))
                .unwrap_or(false)
        })
        .collect();
    Ok(make_graph(sub_nodes, sub_edges, directed))
}

/// node_attr(g, id) → Record (attributes for a node)
fn builtin_node_attr(args: Vec<Value>) -> Result<Value> {
    let g = extract_graph(&args[0])?;
    let id = match &args[1] {
        Value::Str(s) => s.as_str(),
        other => {
            return Err(BioLangError::type_error(
                format!("node_attr() id must be Str, got {}", other.type_of()),
                None,
            ))
        }
    };
    let nodes = get_nodes(g);
    match nodes.get(id) {
        Some(v) => Ok(v.clone()),
        None => Ok(Value::Nil),
    }
}

/// Order the nodes so every edge points forwards.
///
/// Returns an empty list when the graph has a cycle, so `len(result) ==
/// node_count(g)` is also the acyclicity test — which is the question four of
/// the Algorithmic Heights problems actually ask. Kahn's algorithm, taking the
/// alphabetically first ready node each time so one graph gives one answer.
fn builtin_topological_sort(args: Vec<Value>) -> Result<Value> {
    let g = extract_graph(&args[0])?;
    let nodes = get_nodes(g);
    let edges = get_edges(g);

    let mut adjacent: HashMap<String, Vec<String>> = HashMap::new();
    let mut indegree: HashMap<String, usize> = HashMap::new();
    for id in nodes.keys() {
        adjacent.entry(id.clone()).or_default();
        indegree.entry(id.clone()).or_insert(0);
    }
    for e in &edges {
        if let Some((from, to)) = edge_endpoints(e) {
            adjacent.entry(from).or_default().push(to.clone());
            *indegree.entry(to).or_insert(0) += 1;
        }
    }

    let mut ready: Vec<String> = indegree
        .iter()
        .filter(|(_, &d)| d == 0)
        .map(|(id, _)| id.clone())
        .collect();
    ready.sort();

    let mut out: Vec<Value> = Vec::with_capacity(nodes.len());
    while let Some(current) = ready.first().cloned() {
        ready.remove(0);
        out.push(Value::Str(current.clone()));
        if let Some(next_nodes) = adjacent.get(&current) {
            for next in next_nodes.clone() {
                if let Some(d) = indegree.get_mut(&next) {
                    *d -= 1;
                    if *d == 0 {
                        ready.push(next);
                        ready.sort();
                    }
                }
            }
        }
    }

    if out.len() != nodes.len() {
        return Ok(Value::List(std::sync::Arc::new(Vec::new())));
    }
    Ok(Value::List(std::sync::Arc::new(out)))
}

// ── Eulerian walks ───────────────────────────────────────────────────
//
// Genome assembly is this problem wearing a costume: reads are edges of a de
// Bruijn graph, and a walk using every edge exactly once spells a sequence
// containing every read. Taken as a record mapping each node to its list of
// targets, which is the shape Rosalind's adjacency lists already have and which
// keeps parallel edges — two reads spanning one junction are two edges, and
// collapsing them drops coverage.

fn read_adjacency(value: &Value, func: &str) -> Result<bl_core::bio_core::euler::Adjacency> {
    let fields = match value {
        Value::Map(fields) | Value::Record(fields) => fields,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "{func}() requires a graph as a record of node -> targets, got {}",
                    other.type_of()
                ),
                None,
            ));
        }
    };

    let as_node = |value: &Value| -> Result<String> {
        match value {
            Value::Str(s) => Ok(s.clone()),
            Value::Int(i) => Ok(i.to_string()),
            other => Err(BioLangError::type_error(
                format!(
                    "{func}() node names must be strings or integers, got {}",
                    other.type_of()
                ),
                None,
            )),
        }
    };

    fields
        .iter()
        .map(|(node, targets)| {
            let listed = match targets {
                Value::List(items) => items.iter().map(as_node).collect::<Result<Vec<_>>>()?,
                // A single target need not be written as a one-element list.
                single => vec![as_node(single)?],
            };
            Ok((node.clone(), listed))
        })
        .collect()
}

fn to_walk(walk: Vec<String>) -> Value {
    Value::List(walk.into_iter().map(Value::Str).collect::<Vec<_>>().into())
}

/// `eulerian_cycle(graph)` or `eulerian_cycle(graph, start)` — a walk using
/// every edge exactly once and returning to where it began.
fn builtin_eulerian_cycle(args: Vec<Value>) -> Result<Value> {
    let graph = read_adjacency(&args[0], "eulerian_cycle")?;
    let start = match args.get(1) {
        Some(Value::Str(s)) => Some(s.clone()),
        Some(Value::Int(i)) => Some(i.to_string()),
        Some(other) => {
            return Err(BioLangError::type_error(
                format!(
                    "eulerian_cycle() start must be a node name, got {}",
                    other.type_of()
                ),
                None,
            ));
        }
        None => None,
    };
    bl_core::bio_core::euler::eulerian_cycle(&graph, start.as_deref())
        .map(to_walk)
        .ok_or_else(|| {
            BioLangError::type_error(
                "eulerian_cycle() found no cycle — the graph must be connected and every \
                 node must have as many edges in as out",
                None,
            )
        })
}

/// `eulerian_path(graph)` — a walk using every edge exactly once, not
/// necessarily returning to its start.
fn builtin_eulerian_path(args: Vec<Value>) -> Result<Value> {
    let graph = read_adjacency(&args[0], "eulerian_path")?;
    bl_core::bio_core::euler::eulerian_path(&graph)
        .map(to_walk)
        .ok_or_else(|| {
            BioLangError::type_error(
                "eulerian_path() found no path — at most one node may have an extra edge \
                 out, at most one an extra edge in, and the edges must be connected",
                None,
            )
        })
}

#[cfg(test)]
mod euler_tests {
    use super::*;
    use std::sync::Arc;

    fn graph(pairs: &[(&str, &[&str])]) -> Value {
        let fields: RecordMap = pairs
            .iter()
            .map(|(node, targets)| {
                (
                    (*node).to_string(),
                    Value::List(
                        targets
                            .iter()
                            .map(|t| Value::Str((*t).to_string()))
                            .collect::<Vec<_>>()
                            .into(),
                    ),
                )
            })
            .collect();
        Value::Record(Arc::new(fields))
    }

    fn names(value: &Value) -> Vec<String> {
        match value {
            Value::List(items) => items
                .iter()
                .map(|v| match v {
                    Value::Str(s) => s.clone(),
                    other => panic!("expected a name, got {other:?}"),
                })
                .collect(),
            other => panic!("expected a list, got {other:?}"),
        }
    }

    #[test]
    fn a_cycle_returns_to_its_start() {
        let walk = builtin_eulerian_cycle(vec![
            graph(&[("a", &["b"]), ("b", &["c"]), ("c", &["a"])]),
            Value::Str("a".into()),
        ])
        .expect("a cycle");
        let walk = names(&walk);
        assert_eq!(walk, ["a", "b", "c", "a"]);
    }

    #[test]
    fn a_path_need_not() {
        let walk =
            builtin_eulerian_path(vec![graph(&[("a", &["b"]), ("b", &["c"])])]).expect("a path");
        assert_eq!(names(&walk), ["a", "b", "c"]);
    }

    #[test]
    fn a_single_target_need_not_be_a_list() {
        let fields: RecordMap = [
            ("a".to_string(), Value::Str("b".into())),
            ("b".to_string(), Value::Str("a".into())),
        ]
        .into_iter()
        .collect();
        let walk = builtin_eulerian_cycle(vec![
            Value::Record(Arc::new(fields)),
            Value::Str("a".into()),
        ])
        .expect("a cycle");
        assert_eq!(names(&walk), ["a", "b", "a"]);
    }

    #[test]
    fn an_impossible_graph_says_why() {
        let error = builtin_eulerian_cycle(vec![graph(&[("a", &["b"])])])
            .expect_err("a lone edge is not a cycle");
        assert!(
            error.to_string().contains("as many edges in as out"),
            "{error}"
        );
    }

    #[test]
    fn integer_node_names_are_accepted() {
        // Rosalind's adjacency lists are numbered, and quoting every node would
        // be noise in the examples.
        let fields: RecordMap = [
            ("0".to_string(), Value::Int(1)),
            ("1".to_string(), Value::Int(0)),
        ]
        .into_iter()
        .collect();
        let walk =
            builtin_eulerian_cycle(vec![Value::Record(Arc::new(fields)), Value::Int(0)]).unwrap();
        assert_eq!(names(&walk), ["0", "1", "0"]);
    }
}
