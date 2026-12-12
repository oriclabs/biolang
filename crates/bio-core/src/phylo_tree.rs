//! Changing and comparing trees: rooting, pruning, ordering, distances
//! between trees and between tips, and writing Newick.

use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub label: String,
    /// The branch to the parent; on the root, whatever was written there.
    pub length: f64,
}

/// A rooted tree; `nodes[0]` is the root.
#[derive(Debug, Clone, PartialEq)]
pub struct Tree {
    pub nodes: Vec<Node>,
}

impl Tree {
    /// From the parent of each node, children in the order of the list.
    pub fn new(rows: Vec<(Option<usize>, String, f64)>) -> Result<Self, String> {
        if rows.is_empty() {
            return Err("the tree has no nodes".into());
        }
        let roots: Vec<usize> = (0..rows.len()).filter(|&i| rows[i].0.is_none()).collect();
        let &[root] = roots.as_slice() else {
            return Err(format!("the tree has {} roots, not one", roots.len()));
        };
        let mut nodes: Vec<Node> = rows
            .into_iter()
            .map(|(parent, label, length)| Node {
                parent,
                children: Vec::new(),
                label,
                length,
            })
            .collect();
        for i in 0..nodes.len() {
            if let Some(p) = nodes[i].parent {
                if p >= nodes.len() {
                    return Err("a node has a parent that is not in the tree".into());
                }
                nodes[p].children.push(i);
            }
        }
        let count = nodes.len();
        let tree = Self { nodes }.renumbered(root);
        if tree.nodes.len() != count {
            return Err("some nodes do not lead to the root".into());
        }
        Ok(tree)
    }

    /// The part below `root`, numbered as Newick text opens the nodes.
    fn renumbered(&self, root: usize) -> Self {
        let mut nodes: Vec<Node> = Vec::with_capacity(self.nodes.len());
        let mut stack = vec![(root, None::<usize>)];
        while let Some((old, parent)) = stack.pop() {
            let new = nodes.len();
            if let Some(p) = parent {
                nodes[p].children.push(new);
            }
            nodes.push(Node {
                parent,
                children: Vec::new(),
                label: self.nodes[old].label.clone(),
                length: self.nodes[old].length,
            });
            for &child in self.nodes[old].children.iter().rev() {
                stack.push((child, Some(new)));
            }
        }
        Self { nodes }
    }

    pub fn is_tip(&self, i: usize) -> bool {
        self.nodes[i].children.is_empty()
    }

    pub fn tips(&self) -> Vec<usize> {
        (0..self.nodes.len()).filter(|&i| self.is_tip(i)).collect()
    }

    /// The tip of each label; tips without one, or with one that another has,
    /// cannot be told apart.
    pub fn tip_index(&self) -> Result<HashMap<&str, usize>, String> {
        let mut out = HashMap::new();
        for i in self.tips() {
            let label = self.nodes[i].label.as_str();
            if label.is_empty() {
                return Err("a tip has no name".into());
            }
            if out.insert(label, i).is_some() {
                return Err(format!("two tips are named '{label}'"));
            }
        }
        Ok(out)
    }

    fn find(&self, names: &[String]) -> Result<HashSet<usize>, String> {
        let index = self.tip_index()?;
        names
            .iter()
            .map(|name| {
                index
                    .get(name.as_str())
                    .copied()
                    .ok_or_else(|| format!("no tip is named '{name}'"))
            })
            .collect()
    }

    pub fn has_lengths(&self) -> bool {
        self.nodes[1..].iter().any(|n| n.length != 0.0)
    }

    /// Whether the names inside the tree are numbers, as support values are.
    /// Those belong to the branch above the node.
    fn labels_are_support(&self) -> bool {
        let mut inner = self.nodes[1..]
            .iter()
            .filter(|n| !n.children.is_empty() && !n.label.is_empty())
            .peekable();
        inner.peek().is_some() && inner.all(|n| n.label.parse::<f64>().is_ok())
    }

    /// The root put on the branch above `branch`, `from_below` away from its
    /// lower end. Inner names that are numbers stay with their branch.
    fn rooted_at(&self, branch: usize, from_below: f64) -> Self {
        let support = self.labels_are_support();
        let mut nodes = self.nodes.clone();
        let whole = nodes[branch].length;
        let Some(above) = nodes[branch].parent else {
            return self.clone();
        };
        // The branches on the way up to the old root turn round.
        let mut way = vec![above];
        while let Some(p) = nodes[way[way.len() - 1]].parent {
            way.push(p);
        }
        let new_root = nodes.len();
        let old: Vec<(f64, String)> = way
            .iter()
            .map(|&i| (nodes[i].length, nodes[i].label.clone()))
            .collect();
        let branch_label = nodes[branch].label.clone();
        nodes[above].children.retain(|&c| c != branch);
        for k in 0..way.len() {
            let i = way[k];
            if k + 1 < way.len() {
                nodes[way[k + 1]].children.retain(|&c| c != i);
                nodes[i].children.push(way[k + 1]);
            }
            nodes[i].parent = Some(if k == 0 { new_root } else { way[k - 1] });
            nodes[i].length = if k == 0 {
                whole - from_below
            } else {
                old[k - 1].0
            };
            if support {
                nodes[i].label = if k == 0 {
                    if nodes[branch].children.is_empty() {
                        String::new()
                    } else {
                        branch_label.clone()
                    }
                } else {
                    old[k - 1].1.clone()
                };
            }
        }
        nodes[branch].parent = Some(new_root);
        nodes[branch].length = from_below;
        nodes.push(Node {
            parent: None,
            children: vec![branch, above],
            label: String::new(),
            length: 0.0,
        });
        let mut out = Self { nodes };
        // The old root may be left with one branch, and then joins nothing,
        // or with none, when it stood on a stem. It is not a tip, so it goes,
        // and so does what then ends in nothing above it.
        let mut left = way[way.len() - 1];
        while let (true, Some(parent)) =
            (out.nodes[left].children.is_empty(), out.nodes[left].parent)
        {
            out.nodes[parent].children.retain(|&c| c != left);
            left = parent;
        }
        out.join_through(left);
        out.renumbered(new_root)
    }

    /// Take out a node with one child, adding its branch to the child's.
    fn join_through(&mut self, i: usize) {
        let (Some(parent), &[child]) = (self.nodes[i].parent, self.nodes[i].children.as_slice())
        else {
            return;
        };
        self.nodes[child].length += self.nodes[i].length;
        self.nodes[child].parent = Some(parent);
        for c in &mut self.nodes[parent].children {
            if *c == i {
                *c = child;
            }
        }
        if self.nodes[child].label.is_empty() && !self.nodes[child].children.is_empty() {
            self.nodes[child].label = std::mem::take(&mut self.nodes[i].label);
        }
    }

    /// The root on the branch between `outgroup` and the rest, `share` of
    /// that branch from the outgroup.
    pub fn reroot(&self, outgroup: &[String], share: f64) -> Result<Self, String> {
        if outgroup.is_empty() {
            return Err("the outgroup is empty".into());
        }
        let wanted = self.find(outgroup)?;
        let all = self.tips().len();
        if wanted.len() == all {
            return Err("the outgroup is every tip of the tree".into());
        }
        let below = self.count_below(&wanted);
        let sizes = self.count_below(&self.tips().into_iter().collect());
        // A branch with the outgroup, and nothing else, on one side of it.
        for i in 1..self.nodes.len() {
            let inside = below[i] == wanted.len() && sizes[i] == wanted.len();
            let outside = below[i] == 0 && sizes[i] == all - wanted.len();
            if !inside && !outside {
                continue;
            }
            // The two branches of a root that joins only two are one branch.
            let siblings = &self.nodes[0].children;
            if self.nodes[i].parent == Some(0) && siblings.len() == 2 {
                let other = if siblings[0] == i {
                    siblings[1]
                } else {
                    siblings[0]
                };
                let whole = self.nodes[i].length + self.nodes[other].length;
                let near = if inside { share } else { 1.0 - share };
                let mut out = self.clone();
                out.nodes[i].length = whole * near;
                out.nodes[other].length = whole - whole * near;
                out.nodes[0].length = 0.0;
                if outside {
                    out.nodes[0].children = vec![other, i];
                } else {
                    out.nodes[0].children = vec![i, other];
                }
                return Ok(out.renumbered(0));
            }
            let length = self.nodes[i].length;
            let mut out = self.rooted_at(i, length * if inside { share } else { 1.0 - share });
            if outside {
                out.nodes[0].children.reverse();
                out = out.renumbered(0);
            }
            return Ok(out);
        }
        // The smallest group that has them all, for the message.
        let group = (0..self.nodes.len())
            .filter(|&i| below[i] == wanted.len())
            .min_by_key(|&i| sizes[i])
            .unwrap_or(0);
        let other = self
            .tips_below(group)
            .into_iter()
            .find(|t| !wanted.contains(t))
            .map_or(String::new(), |t| {
                format!(": '{}' is among them", self.nodes[t].label)
            });
        Err(format!(
            "no branch separates the outgroup from the other tips{other}"
        ))
    }

    /// For each node, how many of `tips` are at or below it.
    fn count_below(&self, tips: &HashSet<usize>) -> Vec<usize> {
        let mut out = vec![0; self.nodes.len()];
        // Children have higher numbers than their parents.
        for i in (0..self.nodes.len()).rev() {
            out[i] += tips.contains(&i) as usize;
            if let Some(p) = self.nodes[i].parent {
                out[p] += out[i];
            }
        }
        out
    }

    fn tips_below(&self, node: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut stack = vec![node];
        while let Some(i) = stack.pop() {
            if self.is_tip(i) {
                out.push(i);
            }
            stack.extend(self.nodes[i].children.iter().rev());
        }
        out
    }

    /// Distance from the root to every node.
    pub fn depths(&self) -> Vec<f64> {
        let mut out = vec![0.0; self.nodes.len()];
        for i in 1..self.nodes.len() {
            out[i] = out[self.nodes[i].parent.unwrap_or(0)] + self.nodes[i].length;
        }
        out
    }

    /// Distances from `start` to every node.
    pub fn distances_from(&self, start: usize) -> Vec<f64> {
        let mut out = vec![f64::NAN; self.nodes.len()];
        out[start] = 0.0;
        let mut stack = vec![start];
        while let Some(i) = stack.pop() {
            let mut go = |j: usize, length: f64, stack: &mut Vec<usize>| {
                if out[j].is_nan() {
                    out[j] = out[i] + length;
                    stack.push(j);
                }
            };
            for &c in &self.nodes[i].children {
                go(c, self.nodes[c].length, &mut stack);
            }
            if let Some(p) = self.nodes[i].parent {
                go(p, self.nodes[i].length, &mut stack);
            }
        }
        out
    }

    /// The distance between every two tips, in the order of `tips()`.
    pub fn tip_distances(&self) -> Vec<Vec<f64>> {
        let tips = self.tips();
        tips.iter()
            .map(|&a| {
                let from = self.distances_from(a);
                tips.iter().map(|&b| from[b]).collect()
            })
            .collect()
    }

    /// The root half way between the two tips furthest apart.
    pub fn midpoint(&self) -> Result<Self, String> {
        let tips = self.tips();
        if tips.len() < 2 {
            return Err("the tree has fewer than two tips".into());
        }
        if self.nodes[1..].iter().any(|n| n.length < 0.0) {
            return Err("a branch has a negative length, so there is no furthest pair".into());
        }
        if !self.has_lengths() {
            return Err("the tree has no branch lengths".into());
        }
        // The furthest tip from any tip is one end of the longest path.
        let furthest = |from: &[f64]| {
            tips.iter().copied().fold(
                tips[0],
                |best, t| if from[t] > from[best] { t } else { best },
            )
        };
        let a = furthest(&self.distances_from(tips[0]));
        let from_a = self.distances_from(a);
        let b = furthest(&from_a);
        let half = from_a[b] / 2.0;
        // Up from the end that is further from where the two paths meet, as
        // the middle lies on its side.
        let depth = self.depths();
        let start = if depth[a] >= depth[b] { a } else { b };
        let mut i = start;
        let mut gone = 0.0;
        while let Some(p) = self.nodes[i].parent {
            let length = self.nodes[i].length;
            if gone + length >= half {
                let from_below = half - gone;
                // Exactly at a node there is nothing to split.
                if p == 0 && (from_below - length).abs() <= 1e-12 * half {
                    return Ok(self.clone());
                }
                let siblings = &self.nodes[0].children;
                if p == 0 && siblings.len() == 2 {
                    let other = if siblings[0] == i {
                        siblings[1]
                    } else {
                        siblings[0]
                    };
                    let mut out = self.clone();
                    out.nodes[other].length += length - from_below;
                    out.nodes[i].length = from_below;
                    return Ok(out);
                }
                return Ok(self.rooted_at(i, from_below));
            }
            gone += length;
            i = p;
        }
        Ok(self.clone())
    }

    /// Without the named tips, or with only them. Nodes left with one child
    /// go, and the branch lengths on either side of them are added.
    pub fn prune(&self, names: &[String], keep: bool) -> Result<Self, String> {
        let named = self.find(names)?;
        let kept: HashSet<usize> = self
            .tips()
            .into_iter()
            .filter(|t| named.contains(t) == keep)
            .collect();
        if kept.is_empty() {
            return Err("no tip would be left".into());
        }
        let below = self.count_below(&kept);
        let mut out = self.clone();
        for node in &mut out.nodes {
            node.children.retain(|&c| below[c] > 0);
        }
        for i in (1..out.nodes.len()).rev() {
            if below[i] > 0 && !self.is_tip(i) {
                out.join_through(i);
            }
        }
        let mut root = 0;
        while let &[child] = out.nodes[root].children.as_slice() {
            root = child;
        }
        out.nodes[root].parent = None;
        if root != 0 {
            out.nodes[root].length = 0.0;
        }
        Ok(out.renumbered(root))
    }

    /// Children in order of the number of tips below them; those with as many
    /// keep their order.
    pub fn ladderize(&self, largest_last: bool) -> Self {
        let sizes = self.count_below(&self.tips().into_iter().collect());
        let mut out = self.clone();
        for node in &mut out.nodes {
            if largest_last {
                node.children.sort_by_key(|&c| sizes[c]);
            } else {
                node.children.sort_by_key(|&c| std::cmp::Reverse(sizes[c]));
            }
        }
        out.renumbered(0)
    }

    /// The groups of tips the branches make, each with its branch length. The
    /// tips are numbered by `index`. Without `rooted` a branch splits the tips
    /// in two, and the side without tip 0 stands for it.
    fn splits(&self, index: &HashMap<&str, usize>, rooted: bool) -> BTreeMap<Vec<u64>, f64> {
        let words = index.len().div_ceil(64);
        let mut below = vec![vec![0u64; words]; self.nodes.len()];
        let mut out = BTreeMap::new();
        for i in (1..self.nodes.len()).rev() {
            if self.is_tip(i) {
                let t = index[self.nodes[i].label.as_str()];
                below[i][t / 64] |= 1 << (t % 64);
            }
            let set = below[i].clone();
            if let Some(p) = self.nodes[i].parent {
                for (a, b) in below[p].iter_mut().zip(&set) {
                    *a |= b;
                }
            }
            let mut key = set;
            if !rooted && key[0] & 1 == 1 {
                for (w, word) in key.iter_mut().enumerate() {
                    let used = index.len() - 64 * w;
                    let mask = if used >= 64 {
                        u64::MAX
                    } else {
                        (1 << used) - 1
                    };
                    *word = !*word & mask;
                }
            }
            // The two branches at a root that joins two are one split, as are
            // those above and below a node with one child.
            *out.entry(key).or_insert(0.0) += self.nodes[i].length;
        }
        out.retain(|key, _| key.iter().any(|w| *w != 0));
        out
    }

    /// Newick text. Branch lengths are written unless all are zero.
    pub fn newick(&self) -> String {
        let lengths = self.has_lengths() || self.nodes[0].length != 0.0;
        let mut out = String::new();
        // A node, or the text that follows one.
        enum Step {
            Open(usize),
            Text(&'static str),
            Close(usize),
        }
        let mut stack = vec![Step::Open(0)];
        while let Some(step) = stack.pop() {
            match step {
                Step::Text(t) => out.push_str(t),
                Step::Open(i) if self.is_tip(i) => {
                    stack.push(Step::Close(i));
                }
                Step::Open(i) => {
                    out.push('(');
                    stack.push(Step::Close(i));
                    stack.push(Step::Text(")"));
                    for (k, &c) in self.nodes[i].children.iter().enumerate().rev() {
                        stack.push(Step::Open(c));
                        if k > 0 {
                            stack.push(Step::Text(","));
                        }
                    }
                }
                Step::Close(i) => {
                    out.push_str(&quoted(&self.nodes[i].label));
                    if lengths && (i > 0 || self.nodes[0].length != 0.0) {
                        out.push_str(&format!(":{}", self.nodes[i].length));
                    }
                }
            }
        }
        out.push(';');
        out
    }
}

fn in_quotes(name: &str, special: &str) -> String {
    if name
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || special.contains(c))
    {
        format!("'{}'", name.replace('\'', "''"))
    } else {
        name.to_string()
    }
}

/// A name as Newick writes it: in quotes when it has a character that means
/// something there.
pub fn quoted(name: &str) -> String {
    in_quotes(name, "()[]{},;:='\"")
}

/// A name as Nexus writes it, where more characters mean something.
pub fn quoted_nexus(name: &str) -> String {
    in_quotes(name, "()[]{}/\\,;:=*'\"`<>")
}

/// How far apart two trees with the same tips are.
#[derive(Debug, Clone, PartialEq)]
pub struct TreeDistance {
    /// Groups in one tree and not the other (Robinson & Foulds 1981).
    pub distance: usize,
    /// The groups of each tree, without those every tree has.
    pub groups: (usize, usize),
    pub shared: usize,
    /// Sum of the differences between the lengths of the branches.
    pub weighted: f64,
    /// Root of the sum of their squares (Kuhner & Felsenstein 1994).
    pub branch_score: f64,
    pub only_first: Vec<Vec<String>>,
    pub only_second: Vec<Vec<String>>,
}

pub fn compare(a: &Tree, b: &Tree, rooted: bool) -> Result<TreeDistance, String> {
    let mut names: Vec<&str> = a.tip_index()?.into_keys().collect();
    names.sort_unstable();
    let others = b.tip_index()?;
    let mut missing: Vec<&str> = names
        .iter()
        .copied()
        .filter(|n| !others.contains_key(n))
        .collect();
    let mut extra: Vec<&str> = others
        .keys()
        .copied()
        .filter(|n| names.binary_search(n).is_err())
        .collect();
    if !missing.is_empty() || !extra.is_empty() {
        extra.sort_unstable();
        let some = |list: &mut Vec<&str>| {
            let more = list.len().saturating_sub(5);
            list.truncate(5);
            let mut text = list.join(", ");
            if more > 0 {
                text.push_str(&format!(" and {more} more"));
            }
            text
        };
        let mut parts = Vec::new();
        if !missing.is_empty() {
            parts.push(format!("only the first has {}", some(&mut missing)));
        }
        if !extra.is_empty() {
            parts.push(format!("only the second has {}", some(&mut extra)));
        }
        return Err(format!(
            "the trees have different tips: {}",
            parts.join("; ")
        ));
    }
    let index: HashMap<&str, usize> = names.iter().enumerate().map(|(i, n)| (*n, i)).collect();
    let (first, second) = (a.splits(&index, rooted), b.splits(&index, rooted));
    let n = names.len();
    // Every tree has the single tips, and the whole.
    let telling = |key: &[u64]| {
        let size: u32 = key.iter().map(|w| w.count_ones()).sum();
        let size = size as usize;
        size > 1 && size < if rooted { n } else { n - 1 }
    };
    let group = |key: &[u64]| -> Vec<String> {
        (0..n)
            .filter(|i| key[i / 64] >> (i % 64) & 1 == 1)
            .map(|i| names[i].to_string())
            .collect()
    };
    let only = |x: &BTreeMap<Vec<u64>, f64>, y: &BTreeMap<Vec<u64>, f64>| -> Vec<Vec<String>> {
        x.keys()
            .filter(|k| telling(k) && !y.contains_key(*k))
            .map(|k| group(k))
            .collect()
    };
    let (only_first, only_second) = (only(&first, &second), only(&second, &first));
    let groups = (
        first.keys().filter(|k| telling(k)).count(),
        second.keys().filter(|k| telling(k)).count(),
    );
    let keys: HashSet<&Vec<u64>> = first.keys().chain(second.keys()).collect();
    let mut apart: Vec<f64> = keys
        .into_iter()
        .map(|k| first.get(k).unwrap_or(&0.0) - second.get(k).unwrap_or(&0.0))
        .collect();
    // In one order, so that the sum is the same on each run.
    apart.sort_by(f64::total_cmp);
    Ok(TreeDistance {
        distance: only_first.len() + only_second.len(),
        shared: groups.0 - only_first.len(),
        groups,
        weighted: apart.iter().map(|d| d.abs()).sum(),
        branch_score: apart.iter().map(|d| d * d).sum::<f64>().sqrt(),
        only_first,
        only_second,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tips(tree: &Tree) -> Vec<String> {
        let mut names: Vec<String> = tree
            .tips()
            .into_iter()
            .map(|i| tree.nodes[i].label.clone())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_new_root_keeps_the_tips_of_trees_with_single_children() {
        let mut state = 11u64;
        let mut next = |below: usize| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            (state >> 33) as usize % below
        };
        for _ in 0..500 {
            // Most nodes are put on a late node, which gives long stems.
            let n = 4 + next(14);
            let mut rows: Vec<(Option<usize>, String, f64)> = vec![(None, String::new(), 0.0)];
            let mut children = vec![0; n];
            for i in 1..n {
                let parent = if next(2) == 0 { i - 1 } else { next(i) };
                children[parent] += 1;
                rows.push((Some(parent), String::new(), 1.0 + next(5) as f64));
            }
            for i in 0..n {
                if children[i] == 0 {
                    rows[i].1 = format!("t{i}");
                }
            }
            let tree = Tree::new(rows).unwrap();
            let expected = tips(&tree);
            if expected.len() < 2 {
                continue;
            }
            for tip in &expected {
                // A tip that all others descend with may have no place for a
                // root; what comes back must have the same tips.
                if let Ok(turned) = tree.reroot(std::slice::from_ref(tip), 0.5) {
                    assert_eq!(tips(&turned), expected, "{} at {tip}", tree.newick());
                }
            }
            let middle = tree.midpoint().unwrap();
            assert_eq!(tips(&middle), expected, "{}", tree.newick());
            let depths = middle.depths();
            let longest = |t: &Tree| {
                t.tip_distances()
                    .iter()
                    .flatten()
                    .fold(0.0f64, |a, b| a.max(*b))
            };
            assert!((longest(&tree) - longest(&middle)).abs() < 1e-9);
            let deepest = middle.tips().iter().fold(0.0f64, |a, &i| a.max(depths[i]));
            assert!((deepest * 2.0 - longest(&tree)).abs() < 1e-9);
        }
    }
}
