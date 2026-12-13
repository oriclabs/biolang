//! gsea_multilevel, running_enrichment and what gsea_plot draws. The
//! statistics are in `bio_core::gsea`.

use crate::text_files::{list, options_arg, record, str_option, type_error};
use bl_core::bio_core::gsea::{significance, Options, Ranking, Significance};
use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::{RecordMap, Table, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Genes from the highest score to the lowest.
pub(crate) struct Ranked {
    pub genes: Vec<String>,
    pub scores: Vec<f64>,
    missing: usize,
}

impl Ranked {
    /// From a table with a column of genes and one of scores.
    pub fn read(value: &Value, options: &RecordMap, func: &str) -> Result<Self> {
        let Value::Table(table) = value else {
            return Err(type_error(
                func,
                format!(
                    "the ranking is a Table with a column of genes and one of scores, got {}",
                    value.type_of()
                ),
            ));
        };
        let column = |option: &str, usual: &str| -> Result<usize> {
            let name = str_option(options, option, func)?.unwrap_or(usual);
            table.col_index(name).ok_or_else(|| {
                type_error(
                    func,
                    format!(
                        "there is no column '{name}'; the columns are {}. Name it with {{{option}: ...}}",
                        table.columns.join(", ")
                    ),
                )
            })
        };
        let (gene, score) = (column("gene_col", "gene")?, column("score_col", "score")?);
        let mut seen = HashSet::new();
        let mut missing = 0;
        let mut pairs = Vec::with_capacity(table.rows.len());
        for (i, row) in table.rows.iter().enumerate() {
            let name = match &row[gene] {
                Value::Str(name) if !name.is_empty() => name.to_string(),
                Value::Nil | Value::Str(_) => {
                    missing += 1;
                    continue;
                }
                other => {
                    return Err(type_error(
                        func,
                        format!("row {} has no gene name but {}", i + 1, other.type_of()),
                    ))
                }
            };
            let value = match &row[score] {
                Value::Int(n) => *n as f64,
                Value::Float(f) if f.is_finite() => *f,
                Value::Nil => {
                    missing += 1;
                    continue;
                }
                Value::Float(f) if f.is_nan() => {
                    missing += 1;
                    continue;
                }
                other => {
                    return Err(type_error(
                        func,
                        format!("the score of {name} is {other}, not a finite number"),
                    ))
                }
            };
            if !seen.insert(name.clone()) {
                return Err(type_error(
                    func,
                    format!("{name} is in the ranking more than once; keep one row for each gene"),
                ));
            }
            pairs.push((name, value));
        }
        if pairs.len() < 2 {
            return Err(type_error(func, "the ranking needs at least two genes"));
        }
        // Stable, so that genes of equal score keep the order given.
        pairs.sort_by(|a, b| b.1.total_cmp(&a.1));
        let (genes, scores) = pairs.into_iter().unzip();
        Ok(Self {
            genes,
            scores,
            missing,
        })
    }

    pub fn positions(&self) -> HashMap<&str, u32> {
        self.genes
            .iter()
            .enumerate()
            .map(|(i, g)| (g.as_str(), i as u32))
            .collect()
    }
}

/// How the running sum is taken.
pub(crate) fn walk_options(options: &RecordMap, func: &str) -> Result<(f64, bool)> {
    let weight = number_option(options, "weight", func)?.unwrap_or(1.0);
    if !(0.0..=10.0).contains(&weight) {
        return Err(type_error(
            func,
            format!("weight is a power from 0 to 10, got {weight}"),
        ));
    }
    let ties = str_option(options, "ties", func)?.unwrap_or("together");
    crate::options::one_of(func, "ties", ties, &["together", "in_order"])?;
    Ok((weight, ties == "together"))
}

fn number_option(options: &RecordMap, key: &str, func: &str) -> Result<Option<f64>> {
    match options.get(key) {
        None | Some(Value::Nil) => Ok(None),
        Some(Value::Int(n)) => Ok(Some(*n as f64)),
        Some(Value::Float(f)) if f.is_finite() => Ok(Some(*f)),
        Some(other) => Err(type_error(func, format!("{key} is a number, got {other}"))),
    }
}

fn whole_option(
    options: &RecordMap,
    key: &str,
    func: &str,
    usual: usize,
    least: usize,
) -> Result<usize> {
    match options.get(key) {
        None | Some(Value::Nil) => Ok(usual),
        Some(Value::Int(n)) if *n >= least as i64 => Ok(*n as usize),
        Some(other) => Err(type_error(
            func,
            format!("{key} is a whole number from {least} up, got {other}"),
        )),
    }
}

/// Read gene sets written as a list of `{name, genes}` records.
///
/// That is how the tutorials and the enrichment examples all write them, and it
/// keeps set order readable in source. Shared by `enrich`/`ora` and `gsea` so
/// the two cannot drift into accepting different shapes.
/// The gene sets in the order given: with ties in p-value, results follow it.
pub(crate) fn parse_gene_set_list(value: &Value, func: &str) -> Result<Vec<(String, Vec<String>)>> {
    let items = match value {
        Value::List(items) => items,
        _ => {
            return Err(BioLangError::type_error(
                format!("{func}() gene sets must be a List of {{name, genes}} records"),
                None,
            ))
        }
    };

    let mut sets: Vec<(String, Vec<String>)> = Vec::new();
    for item in items.iter() {
        let record = match item {
            Value::Record(fields) | Value::Map(fields) => fields,
            _ => {
                return Err(BioLangError::type_error(
                    format!("{func}() gene sets must be {{name, genes}} records"),
                    None,
                ))
            }
        };
        let name = match record.get("name").and_then(|v| v.as_str()) {
            Some(name) => name.to_string(),
            None => {
                return Err(BioLangError::type_error(
                    format!("{func}() gene set needs a string 'name'"),
                    None,
                ))
            }
        };
        let genes = match record.get("genes") {
            Some(Value::List(items)) => items
                .iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect(),
            _ => {
                return Err(BioLangError::type_error(
                    format!("{func}() gene set '{name}' needs a 'genes' list"),
                    None,
                ))
            }
        };
        // A name given twice keeps its place, with the later genes.
        match sets.iter_mut().find(|(existing, _)| *existing == name) {
            Some(set) => set.1 = genes,
            None => sets.push((name, genes)),
        }
    }
    Ok(sets)
}

/// The sets in the order given.
fn read_sets(value: &Value, func: &str) -> Result<Vec<(String, Vec<String>)>> {
    match value {
        Value::Record(map) | Value::Map(map) => map
            .iter()
            .map(|(name, genes)| match genes {
                Value::List(_) => Ok((name.clone(), strings(genes, func)?)),
                other => Err(type_error(
                    func,
                    format!("the set {name} is a List of genes, got {}", other.type_of()),
                )),
            })
            .collect(),
        Value::List(_) => parse_gene_set_list(value, func),
        other => Err(type_error(
            func,
            format!(
                "the gene sets are a Map of names to genes or a List of {{name, genes}}, got {}",
                other.type_of()
            ),
        )),
    }
}

fn strings(value: &Value, func: &str) -> Result<Vec<String>> {
    let Value::List(items) = value else {
        return Err(type_error(
            func,
            format!("the set is a List of genes, got {}", value.type_of()),
        ));
    };
    items
        .iter()
        .map(|item| match item {
            Value::Str(s) => Ok(s.to_string()),
            other => Err(type_error(
                func,
                format!("a gene is a string, got {}", other.type_of()),
            )),
        })
        .collect()
}

/// The sorted positions of `genes` in the ranking.
pub(crate) fn hits_of(genes: &[String], positions: &HashMap<&str, u32>) -> Vec<u32> {
    let mut hits: Vec<u32> = genes
        .iter()
        .filter_map(|g| positions.get(g.as_str()).copied())
        .collect();
    hits.sort_unstable();
    hits.dedup();
    hits
}

/// Those of the set's genes that make the score: up to the highest point of
/// the running sum, or from the lowest on.
pub(crate) fn leading_edge<'a>(
    ranked: &'a Ranked,
    hits: &[u32],
    score: f64,
    at: usize,
) -> Vec<&'a str> {
    hits.iter()
        .filter(|&&h| ((h as usize) < at) == (score >= 0.0))
        .map(|&h| ranked.genes[h as usize].as_str())
        .collect()
}

fn text(s: impl Into<String>) -> Value {
    Value::Str(s.into())
}

fn float(x: f64) -> Value {
    if x.is_nan() {
        Value::Nil
    } else {
        Value::Float(x)
    }
}

/// Every thread holds this many scores at a time.
const MOST_PERMUTATIONS: usize = 1_000_000;
/// And this many sets, each with its genes.
const MOST_SAMPLES: usize = 10_001;

struct Task<'a> {
    name: &'a str,
    hits: Vec<u32>,
}

pub(crate) fn gsea_multilevel(args: &[Value]) -> Result<Value> {
    let func = "gsea_multilevel";
    let options = options_arg(
        args,
        2,
        func,
        &[
            "gene_col",
            "score_col",
            "min_size",
            "max_size",
            "weight",
            "ties",
            "seed",
            "permutations",
            "sample_size",
            "smallest_p",
        ],
    )?;
    let ranked = Ranked::read(&args[0], &options, func)?;
    let sets = read_sets(&args[1], func)?;
    let (weight, together) = walk_options(&options, func)?;
    let min_size = whole_option(&options, "min_size", func, 15, 1)?;
    let max_size = whole_option(&options, "max_size", func, 500, 1)?;
    if min_size > max_size {
        return Err(type_error(
            func,
            format!("min_size {min_size} is above max_size {max_size}"),
        ));
    }
    let permutations = whole_option(&options, "permutations", func, 1000, 100)?;
    if permutations > MOST_PERMUTATIONS {
        return Err(type_error(
            func,
            format!("permutations is at most {MOST_PERMUTATIONS}, got {permutations}; smaller p-values come from the levels, not from more permutations"),
        ));
    }
    // Odd, so that the sample has a middle.
    let sample_size = whole_option(&options, "sample_size", func, 101, 11)? | 1;
    if sample_size > MOST_SAMPLES {
        return Err(type_error(
            func,
            format!(
                "sample_size is at most {MOST_SAMPLES}, got {}",
                options["sample_size"]
            ),
        ));
    }
    let smallest = number_option(&options, "smallest_p", func)?.unwrap_or(1e-50);
    if !(1e-300..1.0).contains(&smallest) {
        return Err(type_error(
            func,
            format!("smallest_p is from 1e-300 up to 1, got {smallest:e}"),
        ));
    }
    let seed = match options.get("seed") {
        None | Some(Value::Nil) => 1,
        Some(Value::Int(n)) => *n,
        Some(other) => {
            return Err(type_error(
                func,
                format!("seed is a whole number, got {other}"),
            ))
        }
    };

    let ranking = Ranking::new(&ranked.scores, weight, together);
    let positions = ranked.positions();
    let n = ranked.genes.len();
    let mut tasks: Vec<Task> = Vec::new();
    let mut left_out = Vec::new();
    for (name, genes) in &sets {
        let hits = hits_of(genes, &positions);
        let reason = if hits.len() < min_size {
            format!("fewer than {min_size} genes in the ranking")
        } else if hits.len() > max_size {
            format!("more than {max_size} genes in the ranking")
        } else if hits.len() == n {
            "every gene of the ranking is in it".to_string()
        } else {
            tasks.push(Task { name, hits });
            continue;
        };
        left_out.push(vec![
            text(name.clone()),
            Value::Int(hits.len() as i64),
            text(reason),
        ]);
    }

    let extents: Vec<_> = tasks.iter().map(|t| ranking.score(&t.hits)).collect();
    // Sets of one size share their random sets.
    let mut by_size: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, task) in tasks.iter().enumerate() {
        by_size.entry(task.hits.len()).or_default().push(i);
    }
    let work: Vec<(usize, Vec<usize>)> = by_size.into_iter().collect();
    let core = Options {
        seed: seed as u64,
        permutations,
        sample_size,
        smallest,
    };
    let answers = each_size(&work, |size, members, stop| {
        let scores: Vec<f64> = members.iter().map(|&i| extents[i].score).collect();
        significance(&ranking, size, &scores, &core, stop)
    });
    crate::interrupt::check()?;
    let mut found: Vec<Option<Significance>> = vec![None; tasks.len()];
    for ((_, members), answer) in work.iter().zip(answers) {
        let Some(answer) = answer else {
            return Err(BioLangError::runtime(
                ErrorKind::Interrupted,
                format!("{func}(): the run was stopped"),
                None,
            ));
        };
        for (&i, s) in members.iter().zip(answer) {
            found[i] = Some(s);
        }
    }

    let p: Vec<f64> = found
        .iter()
        .map(|s| s.map_or(f64::NAN, |s| s.p_value))
        .collect();
    // A set without a p-value was not tested and does not count.
    let tested: Vec<usize> = (0..p.len()).filter(|&i| p[i].is_finite()).collect();
    let values: Vec<f64> = tested.iter().map(|&i| p[i]).collect();
    let mut adjusted = vec![f64::NAN; p.len()];
    for (&i, q) in tested
        .iter()
        .zip(bl_core::bio_core::rnaseq::nb::benjamini_hochberg(&values))
    {
        adjusted[i] = q;
    }
    let mut order: Vec<usize> = (0..tasks.len()).collect();
    order.sort_by(|&a, &b| {
        let key = |i: usize| (p[i], -found[i].map_or(0.0, |s| s.normalized.abs()));
        let ((pa, na), (pb, nb)) = (key(a), key(b));
        pa.total_cmp(&pb).then(na.total_cmp(&nb))
    });
    let mut notes = Vec::new();
    if ranked.missing > 0 {
        notes.push(format!(
            "{} rows without a gene or a score were left out",
            ranked.missing
        ));
    }
    let tied = Ranking::new(&ranked.scores, weight, true).tied();
    if tied > 0 {
        notes.push(if together {
            format!("{tied} of {n} genes share their score with another; each group of them is one step of the running sum")
        } else {
            format!("{tied} of {n} genes share their score with another; they are taken in the order given, which the results depend on")
        });
    }
    if ranked.scores.iter().all(|s| *s >= 0.0) || ranked.scores.iter().all(|s| *s <= 0.0) {
        notes.push(
            "all scores have the same sign, so a set at the other end of the ranking says only that it has the weakest scores".to_string(),
        );
    }
    let bounds = found.iter().flatten().filter(|s| s.bound).count();
    if bounds > 0 {
        notes.push(format!(
            "{bounds} p-values are upper limits; their log2_error is nil"
        ));
    }
    let unknown = p.iter().filter(|p| p.is_nan()).count();
    if unknown > 0 {
        notes.push(format!(
            "{unknown} sets have no p-value, as no random set scored on their side"
        ));
    }
    let rows = order
        .iter()
        .map(|&i| {
            let s = found[i].expect("every set was answered");
            let e = extents[i];
            vec![
                text(tasks[i].name),
                Value::Int(tasks[i].hits.len() as i64),
                Value::Float(e.score),
                float(s.normalized),
                float(s.p_value),
                float(adjusted[i]),
                float(s.log2_error),
                text(leading_edge(&ranked, &tasks[i].hits, e.score, e.at).join(",")),
            ]
        })
        .collect();
    let columns = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    Ok(record(vec![
        (
            "method",
            text("preranked GSEA, p-values by adaptive multilevel split Monte Carlo"),
        ),
        (
            "results",
            Value::Table(Table::new(
                columns(&[
                    "term",
                    "size",
                    "es",
                    "nes",
                    "p_value",
                    "fdr",
                    "log2_error",
                    "leading_edge",
                ]),
                rows,
            )),
        ),
        (
            "left_out",
            Value::Table(Table::new(columns(&["term", "size", "reason"]), left_out)),
        ),
        ("genes", Value::Int(n as i64)),
        (
            "options",
            record(vec![
                ("min_size", Value::Int(min_size as i64)),
                ("max_size", Value::Int(max_size as i64)),
                ("weight", Value::Float(weight)),
                ("ties", text(if together { "together" } else { "in_order" })),
                ("seed", Value::Int(seed)),
                ("permutations", Value::Int(permutations as i64)),
                ("sample_size", Value::Int(sample_size as i64)),
                ("smallest_p", Value::Float(smallest)),
            ]),
        ),
        ("notes", list(notes.into_iter().map(text))),
    ]))
}

/// `answer` for every size, on all processors where there are threads. Each
/// size has random numbers of its own, so the number of threads does not
/// change the results.
fn each_size<T: Send>(
    work: &[(usize, Vec<usize>)],
    answer: impl Fn(usize, &[usize], &dyn Fn() -> bool) -> T + Sync,
) -> Vec<T> {
    // Asked for here, as the flag belongs to this thread.
    let flag = crate::interrupt::interrupt_flag();
    let stop = || {
        flag.as_ref()
            .is_some_and(|f| f.load(std::sync::atomic::Ordering::Relaxed))
    };
    let one = |item: &(usize, Vec<usize>)| answer(item.0, &item.1, &stop);
    #[cfg(target_arch = "wasm32")]
    let threads = 1;
    #[cfg(not(target_arch = "wasm32"))]
    let threads = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(work.len());
    if threads <= 1 {
        return work.iter().map(|item| one(item)).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut out: Vec<(usize, T)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                let (next, one) = (&next, &one);
                let starved = bl_core::bio_core::starved::current();
                scope.spawn(move || {
                    starved.install();
                    let mut mine = Vec::new();
                    loop {
                        // The largest sets take longest, so they go first.
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(i) = work.len().checked_sub(i + 1) else {
                            return mine;
                        };
                        mine.push((i, one(&work[i])));
                    }
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("a gene-set thread panicked"))
            .collect()
    });
    out.sort_by_key(|(i, _)| *i);
    out.into_iter().map(|(_, t)| t).collect()
}

/// The running sum of one set, as numbers.
pub(crate) struct Walk {
    pub ranked: Ranked,
    pub hits: Vec<u32>,
    pub score: f64,
    pub at: usize,
    pub curve: Vec<(usize, f64)>,
}

pub(crate) fn walk(args: &[Value], options: &RecordMap, func: &str) -> Result<Walk> {
    let ranked = Ranked::read(&args[0], options, func)?;
    let genes = strings(&args[1], func)?;
    let (weight, together) = walk_options(options, func)?;
    let hits = hits_of(&genes, &ranked.positions());
    if hits.is_empty() {
        return Err(type_error(
            func,
            "none of the set's genes is in the ranking",
        ));
    }
    if hits.len() == ranked.genes.len() {
        return Err(type_error(func, "every gene of the ranking is in the set"));
    }
    let ranking = Ranking::new(&ranked.scores, weight, together);
    let extent = ranking.score(&hits);
    let curve = ranking.running_sum(&hits);
    Ok(Walk {
        ranked,
        hits,
        score: extent.score,
        at: extent.at,
        curve,
    })
}

pub(crate) fn running_enrichment(args: &[Value]) -> Result<Value> {
    let func = "running_enrichment";
    let options = options_arg(args, 2, func, &["gene_col", "score_col", "weight", "ties"])?;
    let w = walk(args, &options, func)?;
    let edge = leading_edge(&w.ranked, &w.hits, w.score, w.at);
    Ok(record(vec![
        ("es", Value::Float(w.score)),
        ("at", Value::Int(w.at as i64)),
        ("size", Value::Int(w.hits.len() as i64)),
        ("leading_edge", list(edge.into_iter().map(text))),
        (
            "ranks",
            list(w.hits.iter().map(|&h| Value::Int(h as i64 + 1))),
        ),
        (
            "curve",
            Value::Table(Table::new(
                vec!["genes_passed".into(), "running_sum".into()],
                w.curve
                    .iter()
                    .map(|&(i, s)| vec![Value::Int(i as i64), Value::Float(s)])
                    .collect(),
            )),
        ),
    ]))
}
