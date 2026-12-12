use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::RecordMap;
use bl_core::value::{Arity, Table, Value};

pub fn enrich_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        ("read_gmt", Arity::Exact(1)),
        ("enrich", Arity::Exact(3)),
        ("ora", Arity::Exact(3)),
        ("gsea", Arity::Range(2, 3)),
        ("gsea_multilevel", Arity::Range(2, 3)),
        ("running_enrichment", Arity::Range(2, 3)),
        ("parse_gmt", Arity::Exact(1)),
    ]
}

pub fn is_enrich_builtin(name: &str) -> bool {
    enrich_builtin_list().iter().any(|(n, _)| *n == name)
}

pub fn call_enrich_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "read_gmt" => builtin_read_gmt(args),
        "enrich" => builtin_enrich(args, "enrich"),
        "ora" => builtin_enrich(args, "ora"),
        "gsea" => builtin_gsea(args),
        "gsea_multilevel" => crate::gsea::gsea_multilevel(&args),
        "running_enrichment" => crate::gsea::running_enrichment(&args),
        "parse_gmt" => {
            let text = crate::text_files::str_arg(&args, 0, "parse_gmt", "the text of a GMT file")?;
            Ok(gene_sets_of(text))
        }
        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown enrichment builtin '{name}'"),
            None,
        )),
    }
}

/// Parse GMT format: tab-separated, each line = set_name \t description \t gene1 \t gene2 ...
fn builtin_read_gmt(args: Vec<Value>) -> Result<Value> {
    let path = match &args[0] {
        Value::Str(s) => s.clone(),
        other => {
            return Err(BioLangError::type_error(
                format!("read_gmt() requires Str (path), got {}", other.type_of()),
                None,
            ))
        }
    };

    let content = std::fs::read_to_string(&path).map_err(|e| {
        BioLangError::runtime(
            ErrorKind::IOError,
            format!("read_gmt() failed to read '{}': {}", path, e),
            None,
        )
    })?;

    Ok(gene_sets_of(&content))
}

/// The sets of a GMT file: a name, a description and the genes, between tabs.
fn gene_sets_of(content: &str) -> Value {
    let mut map = RecordMap::new();
    for line in content.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() < 3 {
            continue;
        }
        let name = fields[0].to_string();
        let genes: Vec<Value> = fields[2..]
            .iter()
            .filter(|s| !s.is_empty())
            .map(|s| Value::Str(s.to_string()))
            .collect();
        map.insert(name, Value::List((genes).into()));
    }

    Value::Map((map).into())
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

/// Over-Representation Analysis using hypergeometric test.
/// The normalised enrichment score of Subramanian et al. (2005): `es` over the
/// mean of the null scores of its own sign, as GSEA and fgsea compute it. The
/// mean over every null score, which this used, mixes in the other tail and
/// moves the result: 1.976 where GSEA gives 1.898.
fn normalized_es(es: f64, null_es: &[f64]) -> f64 {
    let same_sign: Vec<f64> = null_es
        .iter()
        .copied()
        .filter(|e| if es >= 0.0 { *e >= 0.0 } else { *e < 0.0 })
        .collect();
    if same_sign.is_empty() {
        return 0.0;
    }
    let mean = same_sign.iter().sum::<f64>() / same_sign.len() as f64;
    if mean == 0.0 {
        0.0
    } else {
        es / mean.abs()
    }
}

/// enrich(genes: List[Str], gene_sets: Map{name → List[Str]}, bg_size: Int) → Table
/// Shared by `enrich` and `ora`; `func` is the name the caller used, so an
/// ora() mistake is not reported against enrich().
fn builtin_enrich(args: Vec<Value>, func: &str) -> Result<Value> {
    let genes: Vec<String> = match &args[0] {
        Value::List(items) => items
            .iter()
            .map(|v| match v {
                Value::Str(s) => Ok(s.clone()),
                _ => Err(BioLangError::type_error(
                    format!("{func}() genes must be List of Str"),
                    None,
                )),
            })
            .collect::<Result<Vec<_>>>()?,
        _ => {
            return Err(BioLangError::type_error(
                format!("{func}() first arg must be List of gene names"),
                None,
            ))
        }
    };

    // In the order given, so that results tied in p-value keep it: a HashMap
    // put them in a different order on each run.
    let gene_sets: Vec<(String, Vec<String>)> = match &args[1] {
        Value::Record(r) => {
            let mut sets = Vec::new();
            for (name, val) in r.iter() {
                match val {
                    Value::List(items) => {
                        sets.push((
                            name.clone(),
                            items
                                .iter()
                                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                                .collect(),
                        ));
                    }
                    _ => {
                        return Err(BioLangError::type_error(
                            format!("{func}() gene_sets values must be Lists"),
                            None,
                        ))
                    }
                }
            }
            sets
        }
        Value::Map(m) => {
            let mut sets = Vec::new();
            for (name, val) in m.iter() {
                match val {
                    Value::List(items) => {
                        let gs: Vec<String> = items
                            .iter()
                            .filter_map(|v| v.as_str().map(|s| s.to_string()))
                            .collect();
                        sets.push((name.clone(), gs));
                    }
                    _ => {
                        return Err(BioLangError::type_error(
                            format!("{func}() gene_sets values must be Lists"),
                            None,
                        ))
                    }
                }
            }
            sets
        }
        Value::List(_) => parse_gene_set_list(&args[1], func)?,
        _ => {
            return Err(BioLangError::type_error(
                format!(
                    "{func}() second arg must be a Map of gene sets, or a List of {{name, genes}}"
                ),
                None,
            ))
        }
    };

    let bg_size = match &args[2] {
        Value::Int(n) => *n as u64,
        _ => {
            return Err(BioLangError::type_error(
                format!("{func}() third arg must be Int (background size)"),
                None,
            ))
        }
    };

    let gene_set_ref: std::collections::HashSet<&str> = genes.iter().map(|s| s.as_str()).collect();
    let n = genes.len() as u64; // number of drawn (query genes)

    let mut results: Vec<(String, usize, f64, Vec<String>)> = Vec::new();

    for (set_name, set_genes) in &gene_sets {
        let big_k = set_genes.len() as u64; // total in this set
        let overlap: Vec<String> = set_genes
            .iter()
            .filter(|g| gene_set_ref.contains(g.as_str()))
            .cloned()
            .collect();
        let k = overlap.len() as u64; // overlap count

        if k == 0 {
            results.push((set_name.clone(), 0, 1.0, vec![]));
            continue;
        }

        // Hypergeometric tail probability: P(X >= k), drawing the n query
        // genes from a background of bg_size that holds big_k set members.
        let (what, size) = if bg_size < big_k {
            (format!("gene set {set_name}"), big_k)
        } else {
            ("the query".to_string(), n)
        };
        if bg_size < size {
            return Err(BioLangError::type_error(
                format!(
                    "{func}() background size {bg_size} is smaller than {what} ({size} genes); \
                     the background counts every gene that could have been picked"
                ),
                None,
            ));
        }
        let upper = n.min(big_k);
        let mut p_value = 0.0;
        for x in k..=upper {
            p_value += bl_core::bio_core::stats_ops::hypergeometric_prob(x, big_k, n, bg_size);
        }
        p_value = p_value.min(1.0);

        results.push((set_name.clone(), k as usize, p_value, overlap));
    }

    // Sort by p_value
    results.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal));

    // BH correction
    let raw_p: Vec<f64> = results.iter().map(|r| r.2).collect();
    let adjusted = bl_core::bio_core::stats_ops::benjamini_hochberg_correction(&raw_p, 0.05);

    // Build output table
    let columns = vec![
        "term".to_string(),
        "overlap".to_string(),
        "p_value".to_string(),
        "fdr".to_string(),
        "genes".to_string(),
    ];
    let mut rows = Vec::new();
    for (i, (name, overlap, p, genes_overlap)) in results.iter().enumerate() {
        rows.push(vec![
            Value::Str(name.clone()),
            Value::Int(*overlap as i64),
            Value::Float(*p),
            Value::Float(adjusted.adjusted_p_values[i]),
            Value::Str(genes_overlap.join(",")),
        ]);
    }

    Ok(Value::Table(Table::new(columns, rows)))
}

/// Gene Set Enrichment Analysis (Subramanian et al. 2005).
/// gsea(ranked_table: Table{gene, score}, gene_sets: Map{name → List[Str]}) → Table
fn builtin_gsea(args: Vec<Value>) -> Result<Value> {
    let table = match &args[0] {
        Value::Table(t) => t,
        other => {
            return Err(BioLangError::type_error(
                format!("gsea() requires Table, got {}", other.type_of()),
                None,
            ))
        }
    };

    // Collected into a sorted Vec, not a HashMap: the permutation RNG advances
    // as the loop below walks the sets, so HashMap iteration order would make
    // each set's null distribution depend on where it happened to land in the
    // hash table — a second, subtler source of run-to-run variation.
    let gene_sets: Vec<(String, Vec<String>)> = match &args[1] {
        // Same as ora(): `{NAME: [...]}` is a Record, and rejecting it made the
        // documented spelling fail.
        Value::Record(r) => {
            let mut sets: Vec<(String, Vec<String>)> = Vec::new();
            for (name, val) in r.iter() {
                if let Value::List(items) = val {
                    sets.push((
                        name.clone(),
                        items
                            .iter()
                            .filter_map(|v| v.as_str().map(|s| s.to_string()))
                            .collect(),
                    ));
                }
            }
            sets.sort_by(|a, b| a.0.cmp(&b.0));
            sets
        }
        Value::Map(m) => {
            let mut sets: Vec<(String, Vec<String>)> = Vec::new();
            for (name, val) in m.iter() {
                if let Value::List(items) = val {
                    let gs: Vec<String> = items
                        .iter()
                        .filter_map(|v| v.as_str().map(|s| s.to_string()))
                        .collect();
                    sets.push((name.clone(), gs));
                }
            }
            sets.sort_by(|a, b| a.0.cmp(&b.0));
            sets
        }
        // Same `{name, genes}` list form that enrich() accepts. Sorted for the
        // same reason as the map branch: the permutation RNG must not depend on
        // the order sets happen to be written in.
        Value::List(_) => {
            let mut sets: Vec<(String, Vec<String>)> =
                parse_gene_set_list(&args[1], "gsea")?.into_iter().collect();
            sets.sort_by(|a, b| a.0.cmp(&b.0));
            sets
        }
        _ => {
            return Err(BioLangError::type_error(
                "gsea() second arg must be a Map of gene sets, or a List of {name, genes}",
                None,
            ))
        }
    };

    // Get gene and score columns
    let gene_idx = table.col_index("gene").ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::TypeError,
            "gsea() table needs 'gene' column",
            None,
        )
    })?;
    let score_idx = table.col_index("score").ok_or_else(|| {
        BioLangError::runtime(
            ErrorKind::TypeError,
            "gsea() table needs 'score' column",
            None,
        )
    })?;

    // Build ranked list (sorted by score descending)
    let mut ranked: Vec<(String, f64)> = Vec::new();
    for row in table.rows.iter() {
        let gene = match &row[gene_idx] {
            Value::Str(s) => s.clone(),
            _ => continue,
        };
        let score = match &row[score_idx] {
            Value::Int(n) => *n as f64,
            Value::Float(f) => *f,
            _ => continue,
        };
        ranked.push((gene, score));
    }
    ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

    let _n_genes = ranked.len();

    // xorshift PRNG for the permutation null.
    //
    // The seed defaults to a fixed constant rather than the clock: GSEA
    // p-values come from a permutation test, so a clock seed makes two runs on
    // identical input disagree, which no reproducible analysis can accept.
    // Pass an explicit seed to vary it deliberately, and record which one.
    let mut rng = match args.get(2) {
        None | Some(Value::Nil) => 0x9E37_79B9_7F4A_7C15,
        Some(Value::Int(n)) => *n as u64,
        Some(other) => {
            return Err(BioLangError::type_error(
                format!("gsea() seed must be Int, got {}", other.type_of()),
                None,
            ))
        }
    };
    if rng == 0 {
        rng = 42; // xorshift is stuck at zero
    }

    let n_perms = 1000usize;

    let mut gsea_results: Vec<(String, f64, f64, f64, f64, String)> = Vec::new();

    for (set_name, set_genes) in &gene_sets {
        let gene_set: std::collections::HashSet<&str> =
            set_genes.iter().map(|s| s.as_str()).collect();

        // Compute enrichment score
        let (es, peak) = es_and_peak(&ranked, &gene_set);

        // Permutation null
        let mut null_es = Vec::with_capacity(n_perms);
        let mut perm_ranked = ranked.clone();
        for _ in 0..n_perms {
            // Shuffle scores
            for i in (1..perm_ranked.len()).rev() {
                rng ^= rng << 13;
                rng ^= rng >> 7;
                rng ^= rng << 17;
                let j = (rng as usize) % (i + 1);
                let tmp = perm_ranked[i].1;
                perm_ranked[i].1 = perm_ranked[j].1;
                perm_ranked[j].1 = tmp;
            }
            perm_ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
            null_es.push(compute_es(&perm_ranked, &gene_set));
        }

        let nes = normalized_es(es, &null_es);

        // (b + 1) / (m + 1), Phipson and Smyth (2010): the observed ordering
        // is itself one of the possible ones, so a permutation p-value cannot
        // be zero. count / m reported 0 for any strong set.
        let as_extreme = if es >= 0.0 {
            null_es.iter().filter(|&&e| e >= es).count()
        } else {
            null_es.iter().filter(|&&e| e <= es).count()
        };
        let p_value = (as_extreme + 1) as f64 / (n_perms + 1) as f64;

        // Leading edge genes
        // The set's genes that build the score: those ranked up to the peak
        // of the running sum for an enriched set, and those after the trough
        // for a depleted one.
        let leading: Vec<String> = ranked
            .iter()
            .enumerate()
            .filter(|(index, (g, _))| {
                gene_set.contains(g.as_str())
                    && if es >= 0.0 {
                        *index <= peak
                    } else {
                        *index > peak
                    }
            })
            .map(|(_, (g, _))| g.clone())
            .collect();

        gsea_results.push((
            set_name.clone(),
            es,
            nes,
            p_value,
            0.0, // FDR placeholder
            leading.join(","),
        ));
    }

    // BH correction on p-values
    let raw_p: Vec<f64> = gsea_results.iter().map(|r| r.3).collect();
    let adjusted = bl_core::bio_core::stats_ops::benjamini_hochberg_correction(&raw_p, 0.05);
    for (i, r) in gsea_results.iter_mut().enumerate() {
        r.4 = adjusted.adjusted_p_values[i];
    }

    // Sort by absolute NES descending
    gsea_results.sort_by(|a, b| {
        b.2.abs()
            .partial_cmp(&a.2.abs())
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let columns = vec![
        "term".to_string(),
        "es".to_string(),
        "nes".to_string(),
        "p_value".to_string(),
        "fdr".to_string(),
        "leading_edge".to_string(),
    ];
    let rows: Vec<Vec<Value>> = gsea_results
        .into_iter()
        .map(|(name, es, nes, p, fdr, leading)| {
            vec![
                Value::Str(name),
                Value::Float(es),
                Value::Float(nes),
                Value::Float(p),
                Value::Float(fdr),
                Value::Str(leading),
            ]
        })
        .collect();

    Ok(Value::Table(Table::new(columns, rows)))
}

/// Compute enrichment score for a ranked gene list and a gene set.
fn compute_es(ranked: &[(String, f64)], gene_set: &std::collections::HashSet<&str>) -> f64 {
    es_and_peak(ranked, gene_set).0
}

/// The enrichment score and the position in the ranking where the running
/// sum is furthest from zero.
fn es_and_peak(
    ranked: &[(String, f64)],
    gene_set: &std::collections::HashSet<&str>,
) -> (f64, usize) {
    let n = ranked.len() as f64;
    let n_hit: f64 = ranked
        .iter()
        .filter(|(g, _)| gene_set.contains(g.as_str()))
        .map(|(_, s)| s.abs())
        .sum();
    let n_miss = n - ranked
        .iter()
        .filter(|(g, _)| gene_set.contains(g.as_str()))
        .count() as f64;

    if n_hit == 0.0 || n_miss == 0.0 {
        return (0.0, 0);
    }

    let mut running_sum = 0.0f64;
    let mut max_dev = 0.0f64;
    let mut peak = 0usize;
    let miss_penalty = 1.0 / n_miss;

    for (index, (gene, score)) in ranked.iter().enumerate() {
        if gene_set.contains(gene.as_str()) {
            running_sum += score.abs() / n_hit;
        } else {
            running_sum -= miss_penalty;
        }
        if running_sum.abs() > max_dev.abs() {
            max_dev = running_sum;
            peak = index;
        }
    }

    (max_dev, peak)
}

#[cfg(test)]
mod tests {
    use super::normalized_es;

    #[test]
    fn nes_divides_by_the_mean_null_score_of_the_same_sign() {
        let nulls = [0.2, 0.4, -0.1, -0.5, 0.6, -0.3];
        // Positive scores: the mean of 0.2, 0.4 and 0.6.
        assert!((normalized_es(0.8, &nulls) - 0.8 / 0.4).abs() < 1e-12);
        // Negative scores: over the mean size of -0.1, -0.5 and -0.3.
        assert!((normalized_es(-0.6, &nulls) - -0.6 / 0.3).abs() < 1e-12);
        // No null score of that sign: nothing to scale by.
        assert_eq!(normalized_es(0.5, &[-0.2, -0.4]), 0.0);
    }
}
