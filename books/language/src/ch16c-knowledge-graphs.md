# Knowledge Graphs

BioLang includes a built-in graph data structure for modeling biological networks — protein interactions, gene regulatory networks, metabolic pathways, and more.

## Creating Graphs

```biolang
# Empty undirected graph
let g = graph()

# Directed graph
let g = graph(true)
```

## Adding Nodes and Edges

Nodes are identified by string IDs and can carry arbitrary attributes:

```biolang
let g = graph()
let g = add_node(g, "BRCA1", {biotype: "protein_coding", chrom: "chr17"})
let g = add_node(g, "TP53", {biotype: "protein_coding", chrom: "chr17"})
let g = add_edge(g, "BRCA1", "TP53", {score: 0.99, source: "STRING"})
```

Adding an edge auto-creates nodes that don't exist yet:

```biolang
let g = graph()
let g = add_edge(g, "A", "B")  # both A and B are created
has_node(g, "A")                # => true
```

<!-- block-equivalents: book-kg-auto-create-nodes -->
<details>
<summary>The same in Python and R, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
# A graph as an adjacency dict: node -> {neighbour: edge attributes}
def graph(directed=False):
    return {"directed": directed, "adj": {}, "attrs": {}}


def add_node(g, node, attrs=None):
    g["adj"].setdefault(node, {})
    g["attrs"][node] = attrs or {}
    return g


def add_edge(g, a, b, attrs=None):
    for n in (a, b):
        if n not in g["adj"]:
            add_node(g, n)
    g["adj"][a][b] = attrs or {}
    if not g["directed"]:
        g["adj"][b][a] = attrs or {}
    return g


g = graph()
g = add_edge(g, "A", "B")  # both A and B are created
"A" in g["adj"]  # => True
```

*R*

```r
library(igraph)

g <- make_empty_graph(directed = FALSE)
# igraph adds vertices before the edges that join them
g <- add_vertices(g, 2, name = c("A", "B"))
g <- add_edges(g, c("A", "B"))
"A" %in% V(g)$name  # => [1] TRUE
```

</details>
<!-- /block-equivalents -->

## Querying the Graph

```biolang
# Build a small PPI network
let g = graph()
let g = add_edge(g, "BRCA1", "TP53", {score: 0.99})
let g = add_edge(g, "TP53", "MDM2", {score: 0.97})
let g = add_edge(g, "BRCA1", "BARD1", {score: 0.95})
let g = add_edge(g, "MDM2", "CDKN2A", {score: 0.85})

# Direct neighbors
neighbors(g, "TP53")           # => ["BRCA1", "MDM2"]

# Node degree
degree(g, "BRCA1")             # => 2

# Shortest path (BFS)
shortest_path(g, "BARD1", "CDKN2A")  # => ["BARD1", "BRCA1", "TP53", "MDM2", "CDKN2A"]

# All nodes and edges
nodes(g)                       # => ["BARD1", "BRCA1", "CDKN2A", "MDM2", "TP53"]
edges(g)                       # Table with from, to, weight columns
```

<!-- block-equivalents: book-kg-query-ppi -->
<details>
<summary>The same in Python and R, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
# A graph as an adjacency dict: node -> {neighbour: edge attributes}
def graph(directed=False):
    return {"directed": directed, "adj": {}, "attrs": {}}


def add_node(g, node, attrs=None):
    g["adj"].setdefault(node, {})
    g["attrs"][node] = attrs or {}
    return g


def add_edge(g, a, b, attrs=None):
    for n in (a, b):
        if n not in g["adj"]:
            add_node(g, n)
    g["adj"][a][b] = attrs or {}
    if not g["directed"]:
        g["adj"][b][a] = attrs or {}
    return g


from collections import deque


def neighbors(g, node):
    return list(g["adj"][node])


def shortest_path(g, start, goal):
    """Breadth-first search; the first path found is a shortest one."""
    prev = {start: None}
    queue = deque([start])
    while queue:
        node = queue.popleft()
        if node == goal:
            path = []
            while node is not None:
                path.append(node)
                node = prev[node]
            return path[::-1]
        for nxt in g["adj"][node]:
            if nxt not in prev:
                prev[nxt] = node
                queue.append(nxt)
    return None


# Build a small PPI network
g = graph()
g = add_edge(g, "BRCA1", "TP53", {"score": 0.99})
g = add_edge(g, "TP53", "MDM2", {"score": 0.97})
g = add_edge(g, "BRCA1", "BARD1", {"score": 0.95})
g = add_edge(g, "MDM2", "CDKN2A", {"score": 0.85})

# Direct neighbors
neighbors(g, "TP53")  # => ['BRCA1', 'MDM2']

# Node degree
len(g["adj"]["BRCA1"])  # => 2

# Shortest path (BFS)
shortest_path(g, "BARD1", "CDKN2A")  # => ['BARD1', 'BRCA1', 'TP53', 'MDM2', 'CDKN2A']

# All nodes, sorted
sorted(g["adj"])  # => ['BARD1', 'BRCA1', 'CDKN2A', 'MDM2', 'TP53']
```

*R*

```r
library(igraph)

# Build a small PPI network
edges <- data.frame(
  from = c("BRCA1", "TP53", "BRCA1", "MDM2"),
  to = c("TP53", "MDM2", "BARD1", "CDKN2A"),
  score = c(0.99, 0.97, 0.95, 0.85)
)
g <- graph_from_data_frame(edges, directed = FALSE)

# Direct neighbors (as a list so a single name stays a list)
as.list(names(neighbors(g, "TP53")))  # => c("BRCA1", "MDM2")

# Node degree
unname(degree(g, "BRCA1"))  # => [1] 2

# Shortest path (BFS)
as.list(names(shortest_paths(g, "BARD1", "CDKN2A")$vpath[[1]]))  # => c("BARD1", "BRCA1", "TP53", "MDM2", "CDKN2A")

# All nodes, sorted
as.list(sort(V(g)$name))  # => c("BARD1", "BRCA1", "CDKN2A", "MDM2", "TP53")
```

</details>
<!-- /block-equivalents -->

## Graph Analysis

### Connected Components

Find disconnected subnetworks:

```biolang
let g = graph()
let g = add_edge(g, "BRCA1", "TP53")
let g = add_edge(g, "BRCA1", "BARD1")
let g = add_node(g, "ISOLATED_GENE")
let g = add_edge(g, "CDK2", "CCND1")

let components = connected_components(g)
println("Number of components: " + str(len(components)))
# 3: [BRCA1, TP53, BARD1], [ISOLATED_GENE], [CDK2, CCND1]
```

<!-- block-equivalents: book-kg-components -->
<details>
<summary>The same in Python and R, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
# A graph as an adjacency dict: node -> {neighbour: edge attributes}
def graph(directed=False):
    return {"directed": directed, "adj": {}, "attrs": {}}


def add_node(g, node, attrs=None):
    g["adj"].setdefault(node, {})
    g["attrs"][node] = attrs or {}
    return g


def add_edge(g, a, b, attrs=None):
    for n in (a, b):
        if n not in g["adj"]:
            add_node(g, n)
    g["adj"][a][b] = attrs or {}
    if not g["directed"]:
        g["adj"][b][a] = attrs or {}
    return g


def connected_components(g):
    seen, components = set(), []
    for start in g["adj"]:
        if start in seen:
            continue
        stack, component = [start], []
        seen.add(start)
        while stack:
            node = stack.pop()
            component.append(node)
            for nxt in g["adj"][node]:
                if nxt not in seen:
                    seen.add(nxt)
                    stack.append(nxt)
        components.append(component)
    return components


g = graph()
g = add_edge(g, "BRCA1", "TP53")
g = add_edge(g, "BRCA1", "BARD1")
g = add_node(g, "ISOLATED_GENE")
g = add_edge(g, "CDK2", "CCND1")

components = connected_components(g)
print("Number of components: " + str(len(components)))
# 3: [BRCA1, TP53, BARD1], [ISOLATED_GENE], [CDK2, CCND1]
```

*R*

```r
library(igraph)

g <- make_empty_graph(directed = FALSE)
g <- add_vertices(g, 6, name = c("BRCA1", "TP53", "BARD1", "ISOLATED_GENE", "CDK2", "CCND1"))
g <- add_edges(g, c("BRCA1", "TP53", "BRCA1", "BARD1", "CDK2", "CCND1"))

components <- components(g)
print(paste0("Number of components: ", components$no))
# 3: [BRCA1, TP53, BARD1], [ISOLATED_GENE], [CDK2, CCND1]
```

</details>
<!-- /block-equivalents -->

### Induced Subgraph

Extract a subgraph containing only specified nodes and their connecting edges:

```biolang
let g = graph()
let g = add_edge(g, "A", "B")
let g = add_edge(g, "B", "C")
let g = add_edge(g, "C", "D")

let sub = subgraph(g, ["A", "B", "C"])
has_edge(sub, "A", "B")    # => true
has_edge(sub, "C", "D")    # => false (D not in subgraph)
```

<!-- block-equivalents: book-kg-subgraph -->
<details>
<summary>The same in Python and R, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
# A graph as an adjacency dict: node -> {neighbour: edge attributes}
def graph(directed=False):
    return {"directed": directed, "adj": {}, "attrs": {}}


def add_node(g, node, attrs=None):
    g["adj"].setdefault(node, {})
    g["attrs"][node] = attrs or {}
    return g


def add_edge(g, a, b, attrs=None):
    for n in (a, b):
        if n not in g["adj"]:
            add_node(g, n)
    g["adj"][a][b] = attrs or {}
    if not g["directed"]:
        g["adj"][b][a] = attrs or {}
    return g


def subgraph(g, keep):
    sub = graph(g["directed"])
    for n in keep:
        add_node(sub, n, g["attrs"].get(n))
    for a in keep:
        for b, attrs in g["adj"][a].items():
            if b in keep:
                sub["adj"][a][b] = attrs
    return sub


g = graph()
g = add_edge(g, "A", "B")
g = add_edge(g, "B", "C")
g = add_edge(g, "C", "D")

sub = subgraph(g, ["A", "B", "C"])
"B" in sub["adj"]["A"]  # => True
"D" in sub["adj"]["C"]  # => False
```

*R*

```r
library(igraph)

g <- make_empty_graph(directed = FALSE)
g <- add_vertices(g, 4, name = c("A", "B", "C", "D"))
g <- add_edges(g, c("A", "B", "B", "C", "C", "D"))

sub <- induced_subgraph(g, c("A", "B", "C"))
are_adjacent(sub, "A", "B")  # => [1] TRUE
# D is not in the subgraph, so ask whether the vertex exists first
"D" %in% V(sub)$name && are_adjacent(sub, "C", "D")  # => [1] FALSE
```

</details>
<!-- /block-equivalents -->

### Node Attributes

```biolang
let g = graph()
let g = add_node(g, "EGFR", {
    biotype: "protein_coding",
    chrom: "chr7",
    pathway: "EGFR signaling"
})

let attrs = node_attr(g, "EGFR")
println(attrs.pathway)    # "EGFR signaling"
```

<!-- block-equivalents: book-kg-node-attributes -->
<details>
<summary>The same in Python and R, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
# A graph as an adjacency dict: node -> {neighbour: edge attributes}
def graph(directed=False):
    return {"directed": directed, "adj": {}, "attrs": {}}


def add_node(g, node, attrs=None):
    g["adj"].setdefault(node, {})
    g["attrs"][node] = attrs or {}
    return g


def add_edge(g, a, b, attrs=None):
    for n in (a, b):
        if n not in g["adj"]:
            add_node(g, n)
    g["adj"][a][b] = attrs or {}
    if not g["directed"]:
        g["adj"][b][a] = attrs or {}
    return g


g = graph()
g = add_node(g, "EGFR", {
    "biotype": "protein_coding",
    "chrom": "chr7",
    "pathway": "EGFR signaling",
})

attrs = g["attrs"]["EGFR"]
print(attrs["pathway"])
```

*R*

```r
library(igraph)

g <- make_empty_graph(directed = FALSE)
g <- add_vertices(g, 1, name = "EGFR",
                  biotype = "protein_coding",
                  chrom = "chr7",
                  pathway = "EGFR signaling")

attrs <- vertex_attr(g, index = "EGFR")
print(attrs$pathway)
```

</details>
<!-- /block-equivalents -->

## Removing Nodes and Edges

```biolang
let g = graph()
let g = add_edge(g, "A", "B")
let g = add_edge(g, "B", "C")

# Remove a single edge
let g = remove_edge(g, "A", "B")
has_edge(g, "A", "B")    # => false

# Remove a node (also removes all connected edges)
let g = remove_node(g, "B")
has_node(g, "B")          # => false
```

<!-- block-equivalents: book-kg-remove -->
<details>
<summary>The same in Python and R, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
# A graph as an adjacency dict: node -> {neighbour: edge attributes}
def graph(directed=False):
    return {"directed": directed, "adj": {}, "attrs": {}}


def add_node(g, node, attrs=None):
    g["adj"].setdefault(node, {})
    g["attrs"][node] = attrs or {}
    return g


def add_edge(g, a, b, attrs=None):
    for n in (a, b):
        if n not in g["adj"]:
            add_node(g, n)
    g["adj"][a][b] = attrs or {}
    if not g["directed"]:
        g["adj"][b][a] = attrs or {}
    return g


g = graph()
g = add_edge(g, "A", "B")
g = add_edge(g, "B", "C")

# Remove a single edge
del g["adj"]["A"]["B"], g["adj"]["B"]["A"]
"B" in g["adj"]["A"]  # => False

# Remove a node (also removes all connected edges)
for other in g["adj"].pop("B"):
    g["adj"][other].pop("B", None)
"B" in g["adj"]  # => False
```

*R*

```r
library(igraph)

g <- make_empty_graph(directed = FALSE)
g <- add_vertices(g, 3, name = c("A", "B", "C"))
g <- add_edges(g, c("A", "B", "B", "C"))

# Remove a single edge
g <- delete_edges(g, get_edge_ids(g, c("A", "B")))
are_adjacent(g, "A", "B")  # => [1] FALSE

# Remove a node (also removes all connected edges)
g <- delete_vertices(g, "B")
"B" %in% V(g)$name  # => [1] FALSE
```

</details>
<!-- /block-equivalents -->

## Directed vs Undirected

By default, graphs are undirected — edges go both ways:

```biolang
let g = graph()
let g = add_edge(g, "A", "B")
neighbors(g, "B")    # => ["A"] — B sees A as neighbor
```

<!-- block-equivalents: book-kg-undirected -->
<details>
<summary>The same in Python and R, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
# A graph as an adjacency dict: node -> {neighbour: edge attributes}
def graph(directed=False):
    return {"directed": directed, "adj": {}, "attrs": {}}


def add_node(g, node, attrs=None):
    g["adj"].setdefault(node, {})
    g["attrs"][node] = attrs or {}
    return g


def add_edge(g, a, b, attrs=None):
    for n in (a, b):
        if n not in g["adj"]:
            add_node(g, n)
    g["adj"][a][b] = attrs or {}
    if not g["directed"]:
        g["adj"][b][a] = attrs or {}
    return g


g = graph()
g = add_edge(g, "A", "B")
list(g["adj"]["B"])  # => ['A']
```

*R*

```r
library(igraph)

g <- make_empty_graph(directed = FALSE)
g <- add_vertices(g, 2, name = c("A", "B"))
g <- add_edges(g, c("A", "B"))
as.list(names(neighbors(g, "B")))  # => c("A")
```

</details>
<!-- /block-equivalents -->

For directed graphs (e.g., regulatory networks):

```biolang
let g = graph(true)
let g = add_edge(g, "TF", "TARGET")
neighbors(g, "TF")      # => ["TARGET"]
neighbors(g, "TARGET")  # => [] — directed, no reverse edge
```

<!-- block-equivalents: book-kg-directed -->
<details>
<summary>The same in Python and R, verified to print the same (<a href="https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md">results</a>)</summary>

*Python*

```python
# A graph as an adjacency dict: node -> {neighbour: edge attributes}
def graph(directed=False):
    return {"directed": directed, "adj": {}, "attrs": {}}


def add_node(g, node, attrs=None):
    g["adj"].setdefault(node, {})
    g["attrs"][node] = attrs or {}
    return g


def add_edge(g, a, b, attrs=None):
    for n in (a, b):
        if n not in g["adj"]:
            add_node(g, n)
    g["adj"][a][b] = attrs or {}
    if not g["directed"]:
        g["adj"][b][a] = attrs or {}
    return g


g = graph(directed=True)
g = add_edge(g, "TF", "TARGET")
list(g["adj"]["TF"])  # => ['TARGET']
list(g["adj"]["TARGET"])  # => []
```

*R*

```r
library(igraph)

g <- make_empty_graph(directed = TRUE)
g <- add_vertices(g, 2, name = c("TF", "TARGET"))
g <- add_edges(g, c("TF", "TARGET"))
# mode = "out": the targets of a node's edges
as.list(names(neighbors(g, "TF", mode = "out")))  # => c("TARGET")
as.list(names(neighbors(g, "TARGET", mode = "out")))  # => list()
```

</details>
<!-- /block-equivalents -->

## Real-World Example: STRING Network Analysis

```biolang
# requires: internet connection
# Fetch protein interactions from STRING
let network = string_network(["BRCA1"], 9606)

# Build graph from API results — network is list of {protein_a, protein_b, score}
let g = graph()
let g = network |> reduce(g, |g, edge|
    add_edge(g, edge.protein_a, edge.protein_b, {score: edge.score})
)

# Find hub genes (highest degree)
let gene_degrees = nodes(g) |> map(|n| {gene: n, deg: degree(g, n)})
gene_degrees
  |> sort_by(|r| -r.deg)
  |> take(10)
  |> each(|r| println(r.gene + ": " + str(r.deg) + " interactions"))

# Check connectivity
let components = connected_components(g)
println("Connected components: " + str(len(components)))
```

## Builtin Reference

| Function | Args | Description |
|---|---|---|
| `graph()` | `[directed]` | Create empty graph (default: undirected) |
| `add_node(g, id, [attrs])` | graph, Str, [Record] | Add node with optional attributes |
| `add_edge(g, from, to, [attrs])` | graph, Str, Str, [Record] | Add edge (auto-creates nodes) |
| `remove_node(g, id)` | graph, Str | Remove node and its edges |
| `remove_edge(g, from, to)` | graph, Str, Str | Remove first matching edge |
| `neighbors(g, id)` | graph, Str | List of neighbor node IDs |
| `degree(g, id)` | graph, Str | Number of edges for a node |
| `shortest_path(g, from, to)` | graph, Str, Str | BFS shortest path (nil if none) |
| `connected_components(g)` | graph | List of node-ID lists per component |
| `nodes(g)` | graph | Sorted list of all node IDs |
| `edges(g)` | graph | Table with from, to, weight columns |
| `has_node(g, id)` | graph, Str | Bool |
| `has_edge(g, from, to)` | graph, Str, Str | Bool |
| `subgraph(g, ids)` | graph, List[Str] | Induced subgraph |
| `node_attr(g, id)` | graph, Str | Attributes record for a node |
