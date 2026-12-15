//! BioLang builtins wrapping bl-apis typed clients.
//!
//! Uses thread_local! to reuse HTTP clients across calls within the same thread,
//! avoiding per-call TLS handshake overhead.

use std::cell::RefCell;

use bl_core::error::{BioLangError, ErrorKind, Result};
use bl_core::value::RecordMap;
use bl_core::value::{Arity, Value};

// ---------------------------------------------------------------------------
// Thread-local shared clients
// ---------------------------------------------------------------------------

thread_local! {
    static NCBI: bl_apis::NcbiClient = bl_apis::NcbiClient::new();
    static ENSEMBL: bl_apis::EnsemblClient = bl_apis::EnsemblClient::new();
    static UNIPROT: bl_apis::UniProtClient = bl_apis::UniProtClient::new();
    static UCSC: bl_apis::UcscClient = bl_apis::UcscClient::new();
    static BIOMART: bl_apis::BioMartClient = bl_apis::BioMartClient::new();
    static KEGG: bl_apis::KeggClient = bl_apis::KeggClient::new();
    static STRING_DB: bl_apis::StringDbClient = bl_apis::StringDbClient::new();
    static PDB: bl_apis::PdbClient = bl_apis::PdbClient::new();
    static REACTOME: bl_apis::ReactomeClient = bl_apis::ReactomeClient::new();
    static GO: bl_apis::GoClient = bl_apis::GoClient::new();
    static NCBI_DATASETS: bl_apis::NcbiDatasetsClient = bl_apis::NcbiDatasetsClient::new();
    // COSMIC requires API key — lazy-init on first use
    static COSMIC: RefCell<Option<bl_apis::CosmicClient>> = const { RefCell::new(None) };
    static BIOCONTAINERS: bl_apis::BioContainersClient = bl_apis::BioContainersClient::new();
    static NFCORE: bl_apis::NfCoreClient = bl_apis::NfCoreClient::new();
    static GALAXY: bl_apis::GalaxyToolShedClient = bl_apis::GalaxyToolShedClient::new();
    static GEO: bl_apis::GeoClient = bl_apis::GeoClient::new();
    static CBIOPORTAL: bl_apis::CbioPortalClient = bl_apis::CbioPortalClient::new();
    static GNOMAD: bl_apis::GnomadClient = bl_apis::GnomadClient::new();
    static GTEX: bl_apis::GtexClient = bl_apis::GtexClient::new();
    static OPENTARGETS: bl_apis::OpenTargetsClient = bl_apis::OpenTargetsClient::new();
    static CLINVAR: bl_apis::ClinVarClient = bl_apis::ClinVarClient::new();
}

fn with_cosmic<F, T>(f: F) -> Result<T>
where
    F: FnOnce(&bl_apis::CosmicClient) -> bl_apis::Result<T>,
{
    COSMIC.with(|cell| {
        let mut opt = cell.borrow_mut();
        if opt.is_none() {
            *opt = Some(bl_apis::CosmicClient::new().map_err(api_err)?);
        }
        f(opt.as_ref().unwrap()).map_err(api_err)
    })
}

// ---------------------------------------------------------------------------
// Three-function registration pattern
// ---------------------------------------------------------------------------

pub fn apis_builtin_list() -> Vec<(&'static str, Arity)> {
    vec![
        // General requests through the shared client (pacing, retries, cache)
        ("api_get", Arity::Range(1, 2)),
        ("api_post", Arity::Range(2, 3)),
        ("api_url", Arity::Exact(2)),
        ("api_key", Arity::Exact(1)),
        ("api_check", Arity::Exact(4)),
        ("url_encode", Arity::Exact(1)),
        ("biolang_version", Arity::Exact(0)),
        // NCBI
        ("ncbi_search", Arity::Range(2, 3)),
        ("ncbi_fetch", Arity::Range(2, 3)),
        ("ncbi_summary", Arity::Exact(2)),
        ("ncbi_gene", Arity::Range(1, 2)),
        ("ncbi_pubmed", Arity::Range(1, 2)),
        ("ncbi_sequence", Arity::Exact(1)),
        // Ensembl
        ("ensembl_gene", Arity::Exact(1)),
        ("ensembl_symbol", Arity::Exact(2)),
        ("ensembl_sequence", Arity::Range(1, 2)),
        ("ensembl_vep", Arity::Exact(1)),
        // UniProt
        ("uniprot_search", Arity::Range(1, 2)),
        ("uniprot_entry", Arity::Exact(1)),
        ("uniprot_fasta", Arity::Exact(1)),
        ("uniprot_features", Arity::Exact(1)),
        ("uniprot_go", Arity::Exact(1)),
        // UCSC
        ("ucsc_genomes", Arity::Exact(0)),
        ("ucsc_sequence", Arity::Exact(4)),
        ("ucsc_tracks", Arity::Exact(1)),
        // BioMart
        ("biomart_query", Arity::Exact(3)),
        // KEGG
        ("kegg_get", Arity::Exact(1)),
        ("kegg_find", Arity::Exact(2)),
        ("kegg_link", Arity::Exact(2)),
        // STRING
        ("string_network", Arity::Exact(2)),
        ("string_enrichment", Arity::Exact(2)),
        // PDB
        ("pdb_entry", Arity::Exact(1)),
        ("pdb_search", Arity::Exact(1)),
        ("pdb_entity", Arity::Exact(2)),
        ("pdb_sequence", Arity::Exact(2)),
        ("pdb_chains", Arity::Exact(1)),
        // PubMed
        ("pubmed_search", Arity::Range(1, 2)),
        ("pubmed_abstract", Arity::Exact(1)),
        // Reactome
        ("reactome_search", Arity::Exact(1)),
        ("reactome_pathways", Arity::Range(1, 2)),
        // GO
        ("go_term", Arity::Exact(1)),
        ("go_annotations", Arity::Range(1, 2)),
        ("go_children", Arity::Exact(1)),
        ("go_parents", Arity::Exact(1)),
        ("go_ancestors", Arity::Exact(1)),
        ("go_descendants", Arity::Exact(1)),
        // COSMIC
        ("cosmic_gene", Arity::Exact(1)),
        // NCBI Datasets
        ("datasets_gene", Arity::Range(1, 2)),
        // BioContainers
        ("biocontainers_search", Arity::Range(1, 2)),
        ("biocontainers_popular", Arity::Range(0, 1)),
        ("biocontainers_info", Arity::Exact(1)),
        ("biocontainers_versions", Arity::Exact(1)),
        // nf-core
        ("nfcore_list", Arity::Range(0, 2)),
        ("nfcore_search", Arity::Range(1, 2)),
        ("nfcore_info", Arity::Exact(1)),
        ("nfcore_releases", Arity::Exact(1)),
        ("nfcore_params", Arity::Exact(1)),
        // Galaxy ToolShed
        ("galaxy_search", Arity::Range(1, 2)),
        ("galaxy_popular", Arity::Range(0, 1)),
        ("galaxy_categories", Arity::Exact(0)),
        ("galaxy_tool", Arity::Exact(2)),
        // Config
        ("api_endpoints", Arity::Exact(0)),
        // Utility
        ("bio_icon", Arity::Exact(1)),
        ("paper_score", Arity::Range(1, 2)),
        // GEO
        ("geo_search", Arity::Range(1, 2)),
        ("geo_series", Arity::Exact(1)),
        ("geo_samples", Arity::Range(1, 2)),
        ("geo_platforms", Arity::Range(1, 2)),
        // cBioPortal
        ("cbio_studies", Arity::Range(0, 1)),
        ("cbio_mutations", Arity::Exact(2)),
        ("cbio_clinical", Arity::Exact(1)),
        ("cbio_expression", Arity::Range(2, 3)),
        // gnomAD
        ("gnomad_variant", Arity::Range(1, 2)),
        ("gnomad_gene", Arity::Range(1, 2)),
        ("gnomad_populations", Arity::Range(1, 2)),
        // GTEx
        ("gtex_tissues", Arity::Exact(0)),
        ("gtex_expression", Arity::Exact(1)),
        ("gtex_top_tissues", Arity::Range(1, 2)),
        ("gtex_eqtls", Arity::Exact(2)),
        // Open Targets
        ("ot_target", Arity::Exact(1)),
        ("ot_associations", Arity::Range(1, 2)),
        ("ot_drugs", Arity::Exact(1)),
        ("ot_safety", Arity::Exact(1)),
        // ClinVar
        ("clinvar_search", Arity::Range(1, 2)),
        ("clinvar_variant", Arity::Exact(1)),
        ("clinvar_gene", Arity::Range(1, 2)),
        ("clinvar_pathogenic", Arity::Range(1, 2)),
    ]
}

pub fn is_apis_builtin(name: &str) -> bool {
    matches!(
        name,
        "api_get"
            | "api_post"
            | "api_url"
            | "api_key"
            | "api_check"
            | "url_encode"
            | "biolang_version"
            | "ncbi_search"
            | "ncbi_fetch"
            | "ncbi_summary"
            | "ncbi_gene"
            | "ncbi_pubmed"
            | "ncbi_sequence"
            | "ensembl_gene"
            | "ensembl_symbol"
            | "ensembl_sequence"
            | "ensembl_vep"
            | "uniprot_search"
            | "uniprot_entry"
            | "uniprot_fasta"
            | "uniprot_features"
            | "uniprot_go"
            | "ucsc_genomes"
            | "ucsc_sequence"
            | "ucsc_tracks"
            | "biomart_query"
            | "kegg_get"
            | "kegg_find"
            | "kegg_link"
            | "string_network"
            | "string_enrichment"
            | "pdb_entry"
            | "pdb_search"
            | "pdb_entity"
            | "pdb_sequence"
            | "pdb_chains"
            | "pubmed_search"
            | "pubmed_abstract"
            | "reactome_search"
            | "reactome_pathways"
            | "go_term"
            | "go_annotations"
            | "go_children"
            | "go_parents"
            | "go_ancestors"
            | "go_descendants"
            | "cosmic_gene"
            | "datasets_gene"
            | "biocontainers_search"
            | "biocontainers_popular"
            | "biocontainers_info"
            | "biocontainers_versions"
            | "nfcore_list"
            | "nfcore_search"
            | "nfcore_info"
            | "nfcore_releases"
            | "nfcore_params"
            | "galaxy_search"
            | "galaxy_popular"
            | "galaxy_categories"
            | "galaxy_tool"
            | "api_endpoints"
            | "bio_icon"
            | "paper_score"
            | "geo_search"
            | "geo_series"
            | "geo_samples"
            | "geo_platforms"
            | "cbio_studies"
            | "cbio_mutations"
            | "cbio_clinical"
            | "cbio_expression"
            | "gnomad_variant"
            | "gnomad_gene"
            | "gnomad_populations"
            | "gtex_tissues"
            | "gtex_expression"
            | "gtex_top_tissues"
            | "gtex_eqtls"
            | "ot_target"
            | "ot_associations"
            | "ot_drugs"
            | "ot_safety"
            | "clinvar_search"
            | "clinvar_variant"
            | "clinvar_gene"
            | "clinvar_pathogenic"
    )
}

pub fn call_apis_builtin(name: &str, args: Vec<Value>) -> Result<Value> {
    match name {
        "api_get" => builtin_api_get(args),
        "api_post" => builtin_api_post(args),
        "api_url" => builtin_api_url(args),
        "api_key" => builtin_api_key(args),
        "api_check" => builtin_api_check(args),
        "url_encode" => Ok(Value::Str(encode_query_value(require_str(
            &args[0],
            "url_encode",
        )?))),
        "biolang_version" => Ok(Value::Str(env!("CARGO_PKG_VERSION").to_string())),
        // NCBI
        "ncbi_search" => builtin_ncbi_search(args),
        "ncbi_fetch" => builtin_ncbi_fetch(args),
        "ncbi_summary" => builtin_ncbi_summary(args),
        "ncbi_gene" => builtin_ncbi_gene(args),
        "ncbi_pubmed" => builtin_ncbi_pubmed(args),
        "ncbi_sequence" => builtin_ncbi_sequence(args),
        // Ensembl
        "ensembl_gene" => builtin_ensembl_gene(args),
        "ensembl_symbol" => builtin_ensembl_symbol(args),
        "ensembl_sequence" => builtin_ensembl_sequence(args),
        "ensembl_vep" => builtin_ensembl_vep(args),
        // UniProt
        "uniprot_search" => builtin_uniprot_search(args),
        "uniprot_entry" => builtin_uniprot_entry(args),
        "uniprot_fasta" => builtin_uniprot_fasta(args),
        "uniprot_features" => builtin_uniprot_features(args),
        "uniprot_go" => builtin_uniprot_go(args),
        // UCSC
        "ucsc_genomes" => builtin_ucsc_genomes(args),
        "ucsc_sequence" => builtin_ucsc_sequence(args),
        "ucsc_tracks" => builtin_ucsc_tracks(args),
        // BioMart
        "biomart_query" => builtin_biomart_query(args),
        // KEGG
        "kegg_get" => builtin_kegg_get(args),
        "kegg_find" => builtin_kegg_find(args),
        "kegg_link" => builtin_kegg_link(args),
        // STRING
        "string_network" => builtin_string_network(args),
        "string_enrichment" => builtin_string_enrichment(args),
        // PDB
        "pdb_entry" => builtin_pdb_entry(args),
        "pdb_search" => builtin_pdb_search(args),
        "pdb_entity" => builtin_pdb_entity(args),
        "pdb_sequence" => builtin_pdb_sequence(args),
        "pdb_chains" => builtin_pdb_chains(args),
        "pubmed_search" => builtin_pubmed_search(args),
        "pubmed_abstract" => builtin_pubmed_abstract(args),
        // Reactome
        "reactome_search" => builtin_reactome_search(args),
        "reactome_pathways" => builtin_reactome_pathways(args),
        // GO
        "go_term" => builtin_go_term(args),
        "go_annotations" => builtin_go_annotations(args),
        "go_children" => builtin_go_traversal(args, "children"),
        "go_parents" => builtin_go_traversal(args, "parents"),
        "go_ancestors" => builtin_go_traversal(args, "ancestors"),
        "go_descendants" => builtin_go_traversal(args, "descendants"),
        // COSMIC
        "cosmic_gene" => builtin_cosmic_gene(args),
        // NCBI Datasets
        "datasets_gene" => builtin_datasets_gene(args),
        // BioContainers
        "biocontainers_search" => builtin_biocontainers_search(args),
        "biocontainers_popular" => builtin_biocontainers_popular(args),
        "biocontainers_info" => builtin_biocontainers_info(args),
        "biocontainers_versions" => builtin_biocontainers_versions(args),
        // nf-core
        "nfcore_list" => builtin_nfcore_list(args),
        "nfcore_search" => builtin_nfcore_search(args),
        "nfcore_info" => builtin_nfcore_info(args),
        "nfcore_releases" => builtin_nfcore_releases(args),
        "nfcore_params" => builtin_nfcore_params(args),
        // Galaxy ToolShed
        "galaxy_search" => builtin_galaxy_search(args),
        "galaxy_popular" => builtin_galaxy_popular(args),
        "galaxy_categories" => builtin_galaxy_categories(args),
        "galaxy_tool" => builtin_galaxy_tool(args),
        // Config
        "api_endpoints" => builtin_api_endpoints(),
        // Utility
        "bio_icon" => builtin_bio_icon(args),
        "paper_score" => builtin_paper_score(args),
        // GEO
        "geo_search" => builtin_geo_search(args),
        "geo_series" => builtin_geo_series(args),
        "geo_samples" => builtin_geo_samples(args),
        "geo_platforms" => builtin_geo_platforms(args),
        // cBioPortal
        "cbio_studies" => builtin_cbio_studies(args),
        "cbio_mutations" => builtin_cbio_mutations(args),
        "cbio_clinical" => builtin_cbio_clinical(args),
        "cbio_expression" => builtin_cbio_expression(args),
        // gnomAD
        "gnomad_variant" => builtin_gnomad_variant(args),
        "gnomad_gene" => builtin_gnomad_gene(args),
        "gnomad_populations" => builtin_gnomad_populations(args),
        // GTEx
        "gtex_tissues" => builtin_gtex_tissues(args),
        "gtex_expression" => builtin_gtex_expression(args),
        "gtex_top_tissues" => builtin_gtex_top_tissues(args),
        "gtex_eqtls" => builtin_gtex_eqtls(args),
        // Open Targets
        "ot_target" => builtin_ot_target(args),
        "ot_associations" => builtin_ot_associations(args),
        "ot_drugs" => builtin_ot_drugs(args),
        "ot_safety" => builtin_ot_safety(args),
        // ClinVar
        "clinvar_search" => builtin_clinvar_search(args),
        "clinvar_variant" => builtin_clinvar_variant(args),
        "clinvar_gene" => builtin_clinvar_gene(args),
        "clinvar_pathogenic" => builtin_clinvar_pathogenic(args),

        _ => Err(BioLangError::runtime(
            ErrorKind::NameError,
            format!("unknown API builtin '{name}'"),
            None,
        )),
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn require_str<'a>(val: &'a Value, func: &str) -> Result<&'a str> {
    match val {
        Value::Str(s) => Ok(s.as_str()),
        other => Err(BioLangError::type_error(
            format!("{func}() requires Str, got {}", other.type_of()),
            None,
        )),
    }
}

/// A number of results, a taxonomy id or the like: whole, not negative, and
/// not so large that a service could not take it.
fn require_count(val: &Value, func: &str) -> Result<u32> {
    let n = require_int(val, func)?;
    u32::try_from(n).map_err(|_| {
        BioLangError::type_error(
            format!(
                "{func}(): expected a whole number from 0 to {}, got {n}",
                u32::MAX
            ),
            None,
        )
    })
}

fn require_int(val: &Value, func: &str) -> Result<i64> {
    match val {
        Value::Int(n) => Ok(*n),
        other => Err(BioLangError::type_error(
            format!(
                "{func}() requires Int, got {}{}",
                other.type_of(),
                other.int_hint()
            ),
            None,
        )),
    }
}

fn require_list<'a>(val: &'a Value, func: &str) -> Result<&'a Vec<Value>> {
    match val {
        Value::List(l) => Ok(l),
        other => Err(BioLangError::type_error(
            format!("{func}() requires List, got {}", other.type_of()),
            None,
        )),
    }
}

fn api_err(e: bl_apis::ApiError) -> BioLangError {
    let kind = match e {
        bl_apis::ApiError::Denied(_) => ErrorKind::PermissionDenied,
        _ => ErrorKind::IOError,
    };
    BioLangError::runtime(kind, e.to_string(), None)
}

/// Run a blocking API call with a status indicator on stderr.
/// Shows "⏳ message..." while running, clears when done.
fn with_progress<T>(message: &str, f: impl FnOnce() -> T) -> T {
    use std::io::Write;
    let is_tty = std::io::IsTerminal::is_terminal(&std::io::stderr());
    if is_tty {
        eprint!(
            "{}",
            bl_core::term::err(bl_core::term::GREY, &format!("{message}..."))
        );
        let _ = std::io::stderr().flush();
    }
    let result = f();
    if is_tty {
        eprint!("\r\x1b[K");
        let _ = std::io::stderr().flush();
    }
    // A service that could not be reached may have been answered from the
    // cache: say so where it happens, with the answer's age.
    for stale in bl_apis::take_stale_uses() {
        eprintln!("{} {}", bl_core::term::warning_label(), stale.warning());
    }
    result
}

/// A closing line for a run in which answers came from the cache because
/// their services could not be reached; `None` when none did.
pub fn stale_api_summary() -> Option<String> {
    summarize_stale(&bl_apis::stale_uses_so_far())
}

/// The same uses as JSON records, for structured run events and audit logs:
/// `{source: "stale_cache", service, url, age_secs, reason}`.
pub fn stale_api_records() -> serde_json::Value {
    serde_json::Value::Array(
        bl_apis::stale_uses_so_far()
            .into_iter()
            .map(|stale| {
                serde_json::json!({
                    "source": "stale_cache",
                    "service": stale.service,
                    "url": stale.url,
                    "age_secs": stale.age_secs,
                    "reason": stale.reason,
                })
            })
            .collect(),
    )
}

fn summarize_stale(uses: &[bl_apis::StaleUse]) -> Option<String> {
    if uses.is_empty() {
        return None;
    }
    let mut services: Vec<String> = Vec::new();
    for stale in uses {
        let entry = format!(
            "{}, {} old",
            stale.service,
            bl_apis::describe_age(stale.age_secs)
        );
        if !services.contains(&entry) {
            services.push(entry);
        }
    }
    let count = uses.len();
    Some(format!(
        "{count} {} came from an expired cache because the service could not be reached: {}",
        if count == 1 { "answer" } else { "answers" },
        services.join("; ")
    ))
}

/// Convenience: run an API call with progress, then map_err.
fn api_call<T>(
    label: &str,
    f: impl FnOnce() -> std::result::Result<T, bl_apis::ApiError>,
) -> Result<T> {
    with_progress(label, f).map_err(api_err)
}

// ── api_get / api_post ─────────────────────────────────────────────────────
//
// The general requests the `apis` package is written with. They go through
// the same client as the built-in database clients: requests to a host that
// asks for a gap between them are spaced, a busy service is retried (Retry-After
// and rate-limit headers honoured), GET answers are cached on disk, and when a
// service cannot be reached a cached answer is used with a warning.

/// Percent-encodes a query value (RFC 3986 unreserved characters kept).
fn encode_query_value(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// A query value as text: strings as they are, numbers and booleans written out,
/// a list as repeated values joined by commas.
fn query_text(value: &Value, func: &str, key: &str) -> Result<String> {
    Ok(match value {
        Value::Str(s) => s.clone(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => f.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::List(items) => items
            .iter()
            .map(|v| query_text(v, func, key))
            .collect::<Result<Vec<_>>>()?
            .join(","),
        other => {
            return Err(BioLangError::type_error(
                format!("{func}(): query value {key} must be text, a number, a boolean or a list of them, got {}", other.type_of()),
                None,
            ))
        }
    })
}

/// `url` with the `query` record appended (keys in the record's order; nil values left out).
fn url_with_query(url: &str, query: Option<&Value>, func: &str) -> Result<String> {
    let Some(query) = query.filter(|q| !matches!(q, Value::Nil)) else {
        return Ok(url.to_string());
    };
    let Value::Record(fields) = query else {
        return Err(BioLangError::type_error(
            format!("{func}(): query must be a record such as {{term: \"BRCA1\"}}"),
            None,
        ));
    };
    let mut parts = Vec::new();
    for (key, value) in fields.iter() {
        if matches!(value, Value::Nil) {
            continue;
        }
        parts.push(format!(
            "{}={}",
            encode_query_value(key),
            encode_query_value(&query_text(value, func, key)?)
        ));
    }
    if parts.is_empty() {
        return Ok(url.to_string());
    }
    let joiner = if url.contains('?') { '&' } else { '?' };
    Ok(format!("{url}{joiner}{}", parts.join("&")))
}

fn header_pairs(headers: Option<&Value>, func: &str) -> Result<Vec<(String, String)>> {
    let Some(headers) = headers else {
        return Ok(Vec::new());
    };
    let Value::Record(fields) = headers else {
        return Err(BioLangError::type_error(
            format!("{func}(): headers must be a record of text values"),
            None,
        ));
    };
    fields
        .iter()
        .map(|(k, v)| match v {
            Value::Str(s) => Ok((k.clone(), s.clone())),
            other => Err(BioLangError::type_error(
                format!("{func}(): header {k} must be text, got {}", other.type_of()),
                None,
            )),
        })
        .collect()
}

fn api_options<'a>(
    args: &'a [Value],
    at: usize,
    func: &str,
    allowed: &[&str],
) -> Result<Option<&'a RecordMap>> {
    match args.get(at) {
        None | Some(Value::Nil) => Ok(None),
        Some(Value::Record(opts)) => {
            if let Some(unknown) = opts.keys().find(|k| !allowed.contains(&k.as_str())) {
                return Err(BioLangError::runtime(
                    ErrorKind::TypeError,
                    format!(
                        "{func}(): unknown option {unknown}; options are {}",
                        allowed.join(", ")
                    ),
                    None,
                ));
            }
            Ok(Some(opts))
        }
        Some(other) => Err(BioLangError::type_error(
            format!(
                "{func}(): options must be a record, got {}",
                other.type_of()
            ),
            None,
        )),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Answer {
    Json,
    Text,
    /// Text that must be FASTA; anything else (a web page) is an error and is not cached.
    Fasta,
}

/// "json" (the default), "text", or (for api_get) "fasta".
fn answer_kind(opts: Option<&RecordMap>, func: &str, fasta: bool) -> Result<Answer> {
    match opts.and_then(|o| o.get("as")) {
        None | Some(Value::Nil) => Ok(Answer::Json),
        Some(Value::Str(s)) if s == "json" => Ok(Answer::Json),
        Some(Value::Str(s)) if s == "text" => Ok(Answer::Text),
        Some(Value::Str(s)) if s == "fasta" && fasta => Ok(Answer::Fasta),
        Some(other) => Err(BioLangError::runtime(
            ErrorKind::TypeError,
            format!(
                "{func}(): as must be {}, got {other}",
                if fasta {
                    "\"json\", \"text\" or \"fasta\""
                } else {
                    "\"json\" or \"text\""
                }
            ),
            None,
        )),
    }
}

/// The host a URL names, for the progress line.
fn url_host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

/// The client for one request: the shared one, or one with the `timeout`
/// option's seconds.
fn request_client(opts: Option<&RecordMap>, func: &str) -> Result<bl_apis::BaseClient> {
    match opts.and_then(|o| o.get("timeout")) {
        None | Some(Value::Nil) => Ok(bl_apis::BaseClient::new()),
        Some(Value::Int(n)) if *n > 0 => Ok(bl_apis::BaseClient::with_timeout(
            std::time::Duration::from_secs(*n as u64),
        )),
        Some(Value::Float(f)) if *f > 0.0 && f.is_finite() => Ok(
            bl_apis::BaseClient::with_timeout(std::time::Duration::from_secs_f64(*f)),
        ),
        Some(other) => Err(BioLangError::type_error(
            format!("{func}(): timeout must be a positive number of seconds, got {other}"),
            None,
        )),
    }
}

fn builtin_api_get(args: Vec<Value>) -> Result<Value> {
    let url = require_str(&args[0], "api_get")?;
    let opts = api_options(
        &args,
        1,
        "api_get",
        &["query", "headers", "as", "timeout", "not_found"],
    )?;
    let url = url_with_query(url, opts.and_then(|o| o.get("query")), "api_get")?;
    let headers = header_pairs(opts.and_then(|o| o.get("headers")), "api_get")?;
    let pairs: Vec<(&str, &str)> = headers
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let kind = answer_kind(opts, "api_get", true)?;
    let label = format!("Fetching from {}", url_host(&url));
    let client = request_client(opts, "api_get")?;
    // {not_found: value}: a 404 (the service has no such record) answers
    // with that value instead of an error.
    let not_found = opts.and_then(|o| o.get("not_found")).cloned();
    let fetched: std::result::Result<Value, bl_apis::ApiError> =
        with_progress(&label, || match kind {
            Answer::Json => client
                .get_json_with_headers(&url, &pairs)
                .map(|value| json_to_value(&value)),
            Answer::Text => client.get_text_with_headers(&url, &pairs).map(Value::Str),
            Answer::Fasta => client
                .get_text_as(&url, &pairs, bl_apis::client::TextKind::Fasta)
                .map(Value::Str),
        });
    match (fetched, not_found) {
        (Err(bl_apis::ApiError::Http { status: 404, .. }), Some(value)) => Ok(value),
        (fetched, _) => fetched.map_err(api_err),
    }
}

fn builtin_api_post(args: Vec<Value>) -> Result<Value> {
    let url = require_str(&args[0], "api_post")?;
    let opts = api_options(
        &args,
        2,
        "api_post",
        &["headers", "as", "form", "allow_empty", "timeout"],
    )?;
    if opts.and_then(|o| o.get("headers")).is_some() {
        // BaseClient's POST sends its own JSON or form headers.
        return Err(BioLangError::runtime(
            ErrorKind::TypeError,
            "api_post(): headers are not supported yet; the body is sent as JSON, or as a form with {form: true}".to_string(),
            None,
        ));
    }
    let form = matches!(opts.and_then(|o| o.get("form")), Some(Value::Bool(true)));
    let json = answer_kind(opts, "api_post", false)? == Answer::Json;
    let label = format!("Sending to {}", url_host(url));
    let client = request_client(opts, "api_post")?;
    let allow_empty = matches!(
        opts.and_then(|o| o.get("allow_empty")),
        Some(Value::Bool(true))
    );
    if form {
        let Value::Record(fields) = &args[1] else {
            return Err(BioLangError::type_error(
                "api_post(): with {form: true} the body must be a record".to_string(),
                None,
            ));
        };
        let values: Vec<(String, String)> = fields
            .iter()
            .filter(|(_, v)| !matches!(v, Value::Nil))
            .map(|(k, v)| Ok((k.clone(), query_text(v, "api_post", k)?)))
            .collect::<Result<_>>()?;
        let pairs: Vec<(&str, &str)> = values
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let text = api_call(&label, || client.post_form(url, &pairs))?;
        if allow_empty && text.trim().is_empty() {
            return Ok(Value::Nil);
        }
        if json {
            let value: serde_json::Value = serde_json::from_str(&text).map_err(|e| {
                BioLangError::runtime(
                    ErrorKind::IOError,
                    format!("api_post(): the answer is not JSON ({e}); pass {{as: \"text\"}}"),
                    None,
                )
            })?;
            return Ok(json_to_value(&value));
        }
        return Ok(Value::Str(text));
    }
    let body = crate::json::value_to_json(&args[1]);
    let value = if allow_empty {
        // An empty answer (RCSB search's 204 "no hits") is nil, not an error.
        api_call(&label, || client.post_json_allow_empty(url, &body))?
    } else {
        api_call(&label, || client.post_json(url, &body))?
    };
    if json {
        Ok(json_to_value(&value))
    } else {
        Ok(Value::Str(match value {
            serde_json::Value::String(s) => s,
            other => other.to_string(),
        }))
    }
}

fn builtin_api_url(args: Vec<Value>) -> Result<Value> {
    let service = require_str(&args[0], "api_url")?;
    let default = require_str(&args[1], "api_url")?;
    Ok(Value::Str(bl_apis::config::resolve_url(service, default)))
}

fn builtin_api_key(args: Vec<Value>) -> Result<Value> {
    let name = require_str(&args[0], "api_key")?;
    Ok(bl_apis::client::api_key_variable(name).map_or(Value::Nil, Value::Str))
}

/// `api_check(answer, service, what, paths)`: nil when every dotted path is
/// present and not nil, otherwise the same error the built-in clients raise.
fn builtin_api_check(args: Vec<Value>) -> Result<Value> {
    let service = require_str(&args[1], "api_check")?;
    let what = require_str(&args[2], "api_check")?;
    let paths = list_of_str_refs(require_list(&args[3], "api_check")?, "api_check")?;
    let refs: Vec<&str> = paths.iter().map(|s| s.as_str()).collect();
    let json = crate::json::value_to_json(&args[0]);
    bl_apis::client::require_fields(&json, service, what, &refs).map_err(api_err)?;
    Ok(Value::Nil)
}

/// Convert a serde_json::Value to a BioLang Value.
fn json_to_value(j: &serde_json::Value) -> Value {
    match j {
        serde_json::Value::Null => Value::Nil,
        serde_json::Value::Bool(b) => Value::Bool(*b),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Value::Int(i)
            } else {
                Value::Float(n.as_f64().unwrap_or(0.0))
            }
        }
        serde_json::Value::String(s) => Value::Str(s.clone()),
        serde_json::Value::Array(arr) => {
            Value::List(arr.iter().map(json_to_value).collect::<Vec<_>>().into())
        }
        serde_json::Value::Object(obj) => {
            let mut map = RecordMap::new();
            for (k, v) in obj {
                map.insert(k.clone(), json_to_value(v));
            }
            Value::Record((map).into())
        }
    }
}

fn list_of_str_refs(list: &[Value], func: &str) -> Result<Vec<String>> {
    list.iter()
        .map(|v| match v {
            Value::Str(s) => Ok(s.clone()),
            other => Err(BioLangError::type_error(
                format!("{func}() list items must be Str, got {}", other.type_of()),
                None,
            )),
        })
        .collect()
}

// ---------------------------------------------------------------------------
// NCBI builtins
// ---------------------------------------------------------------------------

fn builtin_ncbi_search(args: Vec<Value>) -> Result<Value> {
    let db = require_str(&args[0], "ncbi_search")?;
    let term = require_str(&args[1], "ncbi_search")?;
    let max = if args.len() > 2 {
        require_count(&args[2], "ncbi_search")? as usize
    } else {
        20
    };
    let result = api_call(&format!("ncbi_search({db}, \"{term}\")"), || {
        NCBI.with(|c| c.esearch(db, term, max))
    })?;
    // Return list of IDs directly for pipe-friendly usage:
    //   ncbi_search("gene", "BRCA1") |> first() |> ncbi_gene()
    Ok(Value::List(
        result
            .ids
            .into_iter()
            .map(Value::Str)
            .collect::<Vec<_>>()
            .into(),
    ))
}

/// `ncbi_fetch(ids, db, rettype?)` — pipe-friendly: ids first so
/// `ncbi_search("gene", "BRCA1") |> first() |> ncbi_fetch("gene")` works.
fn builtin_ncbi_fetch(args: Vec<Value>) -> Result<Value> {
    // Accept either a single ID string or a list of IDs as first arg
    let ids_owned: Vec<String> = match &args[0] {
        Value::Str(s) => vec![s.clone()],
        Value::List(items) => list_of_str_refs(items, "ncbi_fetch")?,
        Value::Int(n) => vec![n.to_string()],
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "ncbi_fetch() ids must be Str, Int, or List, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let db = require_str(&args[1], "ncbi_fetch")?;
    // Default rettype based on database
    let rettype = if args.len() > 2 {
        require_str(&args[2], "ncbi_fetch")?
    } else {
        match db {
            "nucleotide" | "protein" => "fasta",
            "gene" => "xml",
            "pubmed" => "abstract",
            _ => "xml",
        }
    };
    let id_refs: Vec<&str> = ids_owned.iter().map(|s| s.as_str()).collect();
    let text = api_call(&format!("ncbi_fetch({db}, ...)"), || {
        NCBI.with(|c| c.efetch_text(db, &id_refs, rettype))
    })?;
    Ok(Value::Str(text))
}

/// `ncbi_summary(ids, db)` — pipe-friendly: ids first.
fn builtin_ncbi_summary(args: Vec<Value>) -> Result<Value> {
    let ids: Vec<String> = match &args[0] {
        Value::Str(s) => vec![s.clone()],
        Value::Int(n) => vec![n.to_string()],
        Value::List(items) => list_of_str_refs(items, "ncbi_summary")?,
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "ncbi_summary() ids must be Str, Int, or List, got {}",
                    other.type_of()
                ),
                None,
            ))
        }
    };
    let db = require_str(&args[1], "ncbi_summary")?;
    let id_refs: Vec<&str> = ids.iter().map(|s| s.as_str()).collect();
    let docs = api_call(&format!("ncbi_summary({db}, ...)"), || {
        NCBI.with(|c| c.esummary(db, &id_refs))
    })?;
    let items: Vec<Value> = docs
        .into_iter()
        .map(|d| {
            let mut map = RecordMap::new();
            map.insert("uid".to_string(), Value::Str(d.uid));
            for (k, v) in d.fields {
                map.insert(k, json_to_value(&v));
            }
            Value::Record((map).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

fn builtin_ncbi_gene(args: Vec<Value>) -> Result<Value> {
    let term = require_str(&args[0], "ncbi_gene")?;
    let max = if args.len() > 1 {
        require_count(&args[1], "ncbi_gene")? as usize
    } else {
        10
    };
    let result = api_call(&format!("ncbi_gene(\"{term}\")"), || {
        NCBI.with(|c| c.search_gene(term, max))
    })?;
    // If single result, return gene summary directly; otherwise return ID list
    if result.ids.len() == 1 {
        let id = &result.ids[0];
        let summaries = api_call(&format!("ncbi_gene(\"{term}\") summary"), || {
            NCBI.with(|c| c.fetch_gene_summary(&[id.as_str()]))
        })?;
        if let Some(gene) = summaries.into_iter().next() {
            let mut map = RecordMap::new();
            map.insert("id".to_string(), Value::Str(gene.id));
            map.insert("symbol".to_string(), Value::Str(gene.symbol));
            map.insert("name".to_string(), Value::Str(gene.name));
            map.insert("description".to_string(), Value::Str(gene.description));
            map.insert("organism".to_string(), Value::Str(gene.organism));
            map.insert("chromosome".to_string(), Value::Str(gene.chromosome));
            map.insert("location".to_string(), Value::Str(gene.location));
            map.insert("summary".to_string(), Value::Str(gene.summary));
            return Ok(Value::Record((map).into()));
        }
    }
    Ok(Value::List(
        result
            .ids
            .into_iter()
            .map(Value::Str)
            .collect::<Vec<_>>()
            .into(),
    ))
}

fn builtin_ncbi_pubmed(args: Vec<Value>) -> Result<Value> {
    let term = require_str(&args[0], "ncbi_pubmed")?;
    let max = if args.len() > 1 {
        require_count(&args[1], "ncbi_pubmed")? as usize
    } else {
        10
    };
    let result = api_call(&format!("ncbi_pubmed(\"{term}\")"), || {
        NCBI.with(|c| c.search_pubmed(term, max))
    })?;
    Ok(Value::List(
        result
            .ids
            .into_iter()
            .map(Value::Str)
            .collect::<Vec<_>>()
            .into(),
    ))
}

fn builtin_ncbi_sequence(args: Vec<Value>) -> Result<Value> {
    let id = require_str(&args[0], "ncbi_sequence")?;
    let fasta = api_call(&format!("ncbi_sequence(\"{id}\")"), || {
        NCBI.with(|c| c.fetch_sequence(id))
    })?;
    Ok(Value::Str(fasta))
}

// ---------------------------------------------------------------------------
// Ensembl builtins
// ---------------------------------------------------------------------------

fn builtin_ensembl_gene(args: Vec<Value>) -> Result<Value> {
    let id = require_str(&args[0], "ensembl_gene")?;
    let gene = api_call(&format!("ensembl_gene(\"{id}\")"), || {
        ENSEMBL.with(|c| c.gene_by_id(id))
    })?;
    Ok(gene_to_record(&gene))
}

fn builtin_ensembl_symbol(args: Vec<Value>) -> Result<Value> {
    let species = require_str(&args[0], "ensembl_symbol")?;
    let symbol = require_str(&args[1], "ensembl_symbol")?;
    let gene = api_call(
        &format!("ensembl_symbol(\"{species}\", \"{symbol}\")"),
        || ENSEMBL.with(|c| c.gene_by_symbol(species, symbol)),
    )?;
    Ok(gene_to_record(&gene))
}

fn gene_to_record(gene: &bl_apis::ensembl::Gene) -> Value {
    let mut map = RecordMap::new();
    map.insert("id".to_string(), Value::Str(gene.id.clone()));
    map.insert("symbol".to_string(), Value::Str(gene.symbol.clone()));
    map.insert(
        "description".to_string(),
        Value::Str(gene.description.clone()),
    );
    map.insert("species".to_string(), Value::Str(gene.species.clone()));
    map.insert("biotype".to_string(), Value::Str(gene.biotype.clone()));
    map.insert("start".to_string(), Value::Int(gene.start as i64));
    map.insert("end".to_string(), Value::Int(gene.end as i64));
    map.insert("strand".to_string(), Value::Int(gene.strand as i64));
    map.insert(
        "chromosome".to_string(),
        Value::Str(gene.chromosome.clone()),
    );
    map.insert(
        "canonical_transcript".to_string(),
        Value::Str(gene.canonical_transcript.clone()),
    );
    Value::Record((map).into())
}

fn builtin_ensembl_sequence(args: Vec<Value>) -> Result<Value> {
    let id = require_str(&args[0], "ensembl_sequence")?;
    let seq_type = if args.len() > 1 {
        require_str(&args[1], "ensembl_sequence")?
    } else {
        "genomic"
    };
    let seq = api_call(&format!("ensembl_sequence(\"{id}\")"), || {
        ENSEMBL.with(|c| c.sequence_by_id(id, seq_type))
    })?;
    let mut map = RecordMap::new();
    map.insert("id".to_string(), Value::Str(seq.id));
    map.insert("seq".to_string(), Value::Str(seq.seq));
    map.insert("molecule".to_string(), Value::Str(seq.molecule));
    Ok(Value::Record((map).into()))
}

fn builtin_ensembl_vep(args: Vec<Value>) -> Result<Value> {
    let hgvs = require_str(&args[0], "ensembl_vep")?;
    let results = api_call(&format!("ensembl_vep(\"{hgvs}\")"), || {
        ENSEMBL.with(|c| c.vep_hgvs(hgvs))
    })?;
    let items: Vec<Value> = results
        .into_iter()
        .map(|r| {
            let mut map = RecordMap::new();
            map.insert("allele_string".to_string(), Value::Str(r.allele_string));
            map.insert(
                "most_severe_consequence".to_string(),
                Value::Str(r.most_severe_consequence),
            );
            let tcs: Vec<Value> = r
                .transcript_consequences
                .into_iter()
                .map(|tc| {
                    let mut m = RecordMap::new();
                    m.insert("gene_id".to_string(), Value::Str(tc.gene_id));
                    m.insert("transcript_id".to_string(), Value::Str(tc.transcript_id));
                    m.insert("impact".to_string(), Value::Str(tc.impact));
                    m.insert(
                        "consequences".to_string(),
                        Value::List(
                            tc.consequence_terms
                                .into_iter()
                                .map(Value::Str)
                                .collect::<Vec<_>>()
                                .into(),
                        ),
                    );
                    Value::Record((m).into())
                })
                .collect();
            map.insert(
                "transcript_consequences".to_string(),
                Value::List((tcs).into()),
            );
            Value::Record((map).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

// ---------------------------------------------------------------------------
// UniProt builtins
// ---------------------------------------------------------------------------

fn builtin_uniprot_search(args: Vec<Value>) -> Result<Value> {
    let query = require_str(&args[0], "uniprot_search")?;
    let limit = if args.len() > 1 {
        require_count(&args[1], "uniprot_search")? as usize
    } else {
        10
    };
    let entries = api_call(&format!("uniprot_search(\"{query}\")"), || {
        UNIPROT.with(|c| c.search(query, limit))
    })?;
    let items: Vec<Value> = entries.into_iter().map(|e| protein_to_record(&e)).collect();
    Ok(Value::List((items).into()))
}

fn builtin_uniprot_entry(args: Vec<Value>) -> Result<Value> {
    let acc = require_str(&args[0], "uniprot_entry")?;
    let entry = api_call(&format!("uniprot_entry(\"{acc}\")"), || {
        UNIPROT.with(|c| c.entry(acc))
    })?;
    Ok(protein_to_record(&entry))
}

fn protein_to_record(e: &bl_apis::uniprot::ProteinEntry) -> Value {
    let mut map = RecordMap::new();
    map.insert("accession".to_string(), Value::Str(e.accession.clone()));
    map.insert("name".to_string(), Value::Str(e.name.clone()));
    map.insert("organism".to_string(), Value::Str(e.organism.clone()));
    map.insert(
        "sequence_length".to_string(),
        Value::Int(e.sequence_length as i64),
    );
    map.insert(
        "gene_names".to_string(),
        Value::List(
            e.gene_names
                .iter()
                .map(|s| Value::Str(s.clone()))
                .collect::<Vec<_>>()
                .into(),
        ),
    );
    map.insert("function".to_string(), Value::Str(e.function.clone()));
    Value::Record((map).into())
}

fn builtin_uniprot_fasta(args: Vec<Value>) -> Result<Value> {
    let acc = require_str(&args[0], "uniprot_fasta")?;
    let fasta = api_call(&format!("uniprot_fasta(\"{acc}\")"), || {
        UNIPROT.with(|c| c.entry_fasta(acc))
    })?;
    Ok(Value::Str(fasta))
}

fn builtin_uniprot_features(args: Vec<Value>) -> Result<Value> {
    let acc = require_str(&args[0], "uniprot_features")?;
    let feats = api_call(&format!("uniprot_features(\"{acc}\")"), || {
        UNIPROT.with(|c| c.features(acc))
    })?;
    let items: Vec<Value> = feats
        .into_iter()
        .map(|f| {
            let mut map = RecordMap::new();
            map.insert("type".to_string(), Value::Str(f.type_));
            map.insert("location".to_string(), Value::Str(f.location));
            map.insert("description".to_string(), Value::Str(f.description));
            Value::Record((map).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

fn builtin_uniprot_go(args: Vec<Value>) -> Result<Value> {
    let acc = require_str(&args[0], "uniprot_go")?;
    let terms = api_call(&format!("uniprot_go(\"{acc}\")"), || {
        UNIPROT.with(|c| c.go_terms(acc))
    })?;
    let items: Vec<Value> = terms
        .into_iter()
        .map(|t| {
            let mut map = RecordMap::new();
            map.insert("id".to_string(), Value::Str(t.id));
            map.insert("term".to_string(), Value::Str(t.term));
            map.insert("aspect".to_string(), Value::Str(t.aspect));
            Value::Record((map).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

// ---------------------------------------------------------------------------
// UCSC builtins
// ---------------------------------------------------------------------------

fn builtin_ucsc_genomes(_args: Vec<Value>) -> Result<Value> {
    let genomes = api_call("ucsc_genomes()", || UCSC.with(|c| c.list_genomes()))?;
    let items: Vec<Value> = genomes
        .into_iter()
        .map(|g| {
            let mut map = RecordMap::new();
            map.insert("name".to_string(), Value::Str(g.name));
            map.insert("description".to_string(), Value::Str(g.description));
            map.insert("organism".to_string(), Value::Str(g.organism));
            Value::Record((map).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

fn builtin_ucsc_sequence(args: Vec<Value>) -> Result<Value> {
    let genome = require_str(&args[0], "ucsc_sequence")?;
    let chrom = require_str(&args[1], "ucsc_sequence")?;
    let start = require_int(&args[2], "ucsc_sequence")? as u64;
    let end = require_int(&args[3], "ucsc_sequence")? as u64;
    let seq = api_call(&format!("ucsc_sequence(\"{genome}\", \"{chrom}\")"), || {
        UCSC.with(|c| c.get_sequence(genome, chrom, start, end))
    })?;
    Ok(Value::Str(seq))
}

fn builtin_ucsc_tracks(args: Vec<Value>) -> Result<Value> {
    let genome = require_str(&args[0], "ucsc_tracks")?;
    let tracks = api_call(&format!("ucsc_tracks(\"{genome}\")"), || {
        UCSC.with(|c| c.list_tracks(genome))
    })?;
    let items: Vec<Value> = tracks
        .into_iter()
        .map(|t| {
            let mut map = RecordMap::new();
            map.insert("name".to_string(), Value::Str(t.name));
            map.insert("short_label".to_string(), Value::Str(t.short_label));
            map.insert("long_label".to_string(), Value::Str(t.long_label));
            map.insert("type".to_string(), Value::Str(t.type_));
            Value::Record((map).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

// ---------------------------------------------------------------------------
// BioMart builtins
// ---------------------------------------------------------------------------

fn builtin_biomart_query(args: Vec<Value>) -> Result<Value> {
    let dataset = require_str(&args[0], "biomart_query")?;
    let attrs_val = require_list(&args[1], "biomart_query")?;
    let filters_val = require_list(&args[2], "biomart_query")?;

    let attrs = list_of_str_refs(attrs_val, "biomart_query")?;
    let attr_refs: Vec<&str> = attrs.iter().map(|s| s.as_str()).collect();

    // Filters: list of [key, value] pairs
    let mut filter_pairs: Vec<(String, String)> = Vec::new();
    for item in filters_val {
        if let Value::List(pair) = item {
            if pair.len() >= 2 {
                let k = require_str(&pair[0], "biomart_query")?;
                let v = require_str(&pair[1], "biomart_query")?;
                filter_pairs.push((k.to_string(), v.to_string()));
            }
        }
    }
    let filter_refs: Vec<(&str, &str)> = filter_pairs
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();

    let rows = api_call(&format!("biomart_query(\"{dataset}\")"), || {
        BIOMART.with(|c| c.query(dataset, &attr_refs, &filter_refs))
    })?;
    let items: Vec<Value> = rows
        .into_iter()
        .map(|row| Value::List(row.into_iter().map(Value::Str).collect::<Vec<_>>().into()))
        .collect();
    Ok(Value::List((items).into()))
}

// ---------------------------------------------------------------------------
// KEGG builtins
// ---------------------------------------------------------------------------

fn builtin_kegg_get(args: Vec<Value>) -> Result<Value> {
    let entry = require_str(&args[0], "kegg_get")?;
    let text = api_call(&format!("kegg_get(\"{entry}\")"), || {
        KEGG.with(|c| c.get(entry))
    })?;
    Ok(Value::Str(text))
}

fn builtin_kegg_find(args: Vec<Value>) -> Result<Value> {
    let db = require_str(&args[0], "kegg_find")?;
    let query = require_str(&args[1], "kegg_find")?;
    let entries = api_call(&format!("kegg_find(\"{db}\", \"{query}\")"), || {
        KEGG.with(|c| c.find(db, query))
    })?;
    let items: Vec<Value> = entries
        .into_iter()
        .map(|e| {
            let mut map = RecordMap::new();
            map.insert("id".to_string(), Value::Str(e.id));
            map.insert("description".to_string(), Value::Str(e.description));
            Value::Record((map).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

fn builtin_kegg_link(args: Vec<Value>) -> Result<Value> {
    let target = require_str(&args[0], "kegg_link")?;
    let source = require_str(&args[1], "kegg_link")?;
    let links = api_call(&format!("kegg_link(\"{target}\", \"{source}\")"), || {
        KEGG.with(|c| c.link(target, source))
    })?;
    let items: Vec<Value> = links
        .into_iter()
        .map(|l| {
            let mut map = RecordMap::new();
            map.insert("source".to_string(), Value::Str(l.source));
            map.insert("target".to_string(), Value::Str(l.target));
            Value::Record((map).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

// ---------------------------------------------------------------------------
// STRING builtins
// ---------------------------------------------------------------------------

fn builtin_string_network(args: Vec<Value>) -> Result<Value> {
    let ids_val = require_list(&args[0], "string_network")?;
    let species = require_count(&args[1], "string_network")?;
    let ids = list_of_str_refs(ids_val, "string_network")?;
    let id_refs: Vec<&str> = ids.iter().map(|s| s.as_str()).collect();
    let interactions = api_call("string_network(...)", || {
        STRING_DB.with(|c| c.network(&id_refs, species))
    })?;
    let items: Vec<Value> = interactions
        .into_iter()
        .map(|i| {
            let mut map = RecordMap::new();
            map.insert("protein_a".to_string(), Value::Str(i.protein_a));
            map.insert("protein_b".to_string(), Value::Str(i.protein_b));
            map.insert("score".to_string(), Value::Float(i.score));
            Value::Record((map).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

fn builtin_string_enrichment(args: Vec<Value>) -> Result<Value> {
    let ids_val = require_list(&args[0], "string_enrichment")?;
    let species = require_count(&args[1], "string_enrichment")?;
    let ids = list_of_str_refs(ids_val, "string_enrichment")?;
    let id_refs: Vec<&str> = ids.iter().map(|s| s.as_str()).collect();
    let enrichments = api_call("string_enrichment(...)", || {
        STRING_DB.with(|c| c.enrichment(&id_refs, species))
    })?;
    let items: Vec<Value> = enrichments
        .into_iter()
        .map(|e| {
            let mut map = RecordMap::new();
            map.insert("category".to_string(), Value::Str(e.category));
            map.insert("term".to_string(), Value::Str(e.term));
            map.insert("description".to_string(), Value::Str(e.description));
            map.insert("gene_count".to_string(), Value::Int(e.gene_count as i64));
            map.insert("p_value".to_string(), Value::Float(e.p_value));
            map.insert("fdr".to_string(), Value::Float(e.fdr));
            Value::Record((map).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

// ---------------------------------------------------------------------------
// PDB builtins
// ---------------------------------------------------------------------------

fn builtin_pdb_entry(args: Vec<Value>) -> Result<Value> {
    let id = require_str(&args[0], "pdb_entry")?;
    let entry = api_call(&format!("pdb_entry(\"{id}\")"), || {
        PDB.with(|c| c.entry(id))
    })?;
    let mut map = RecordMap::new();
    map.insert("id".to_string(), Value::Str(entry.id));
    map.insert("title".to_string(), Value::Str(entry.title));
    map.insert("method".to_string(), Value::Str(entry.method));
    map.insert(
        "resolution".to_string(),
        entry.resolution.map(Value::Float).unwrap_or(Value::Nil),
    );
    map.insert("release_date".to_string(), Value::Str(entry.release_date));
    map.insert("organism".to_string(), Value::Str(entry.organism));
    Ok(Value::Record((map).into()))
}

fn builtin_pdb_search(args: Vec<Value>) -> Result<Value> {
    let query = require_str(&args[0], "pdb_search")?;
    let ids = api_call(&format!("pdb_search(\"{query}\")"), || {
        PDB.with(|c| c.search(query))
    })?;
    Ok(Value::List(
        ids.into_iter().map(Value::Str).collect::<Vec<_>>().into(),
    ))
}

fn builtin_pdb_entity(args: Vec<Value>) -> Result<Value> {
    let pdb_id = require_str(&args[0], "pdb_entity")?;
    let entity_id = require_count(&args[1], "pdb_entity")?;
    let ent = api_call(&format!("pdb_entity(\"{pdb_id}\", {entity_id})"), || {
        PDB.with(|c| c.entity(pdb_id, entity_id))
    })?;
    Ok(pdb_entity_record(ent))
}

/// One polymer entity as a record. `pdb_entity` and `pdb_chains` give the same one.
fn pdb_entity_record(ent: bl_apis::pdb::PdbEntity) -> Value {
    let mut map = RecordMap::new();
    map.insert("entity_id".into(), Value::Int(ent.entity_id as i64));
    map.insert("description".into(), Value::Str(ent.description));
    map.insert("entity_type".into(), Value::Str(ent.entity_type));
    map.insert("polymer_type".into(), Value::Str(ent.polymer_type));
    map.insert(
        "chains".into(),
        Value::List(
            ent.chains
                .into_iter()
                .map(Value::Str)
                .collect::<Vec<_>>()
                .into(),
        ),
    );
    map.insert("sequence".into(), Value::Str(ent.sequence));
    Value::Record((map).into())
}

fn builtin_pdb_sequence(args: Vec<Value>) -> Result<Value> {
    let pdb_id = require_str(&args[0], "pdb_sequence")?;
    let entity_id = require_count(&args[1], "pdb_sequence")?;
    let entity = api_call(&format!("pdb_sequence(\"{pdb_id}\", {entity_id})"), || {
        PDB.with(|c| c.entity(pdb_id, entity_id))
    })?;
    if entity.sequence.is_empty() {
        return Err(BioLangError::runtime(
            ErrorKind::IOError,
            format!("pdb_sequence(): {pdb_id} entity {entity_id} has no sequence"),
            None,
        ));
    }
    Ok(polymer_sequence(&entity.polymer_type, &entity.sequence))
}

/// A PDB entity's sequence as the type its polymer is. Every entity used to
/// come back as a Protein, so the DNA in a protein-DNA complex did too.
fn polymer_sequence(polymer_type: &str, sequence: &str) -> Value {
    let data = sequence.to_uppercase();
    match polymer_type {
        "DNA" => Value::DNA(bl_core::value::BioSequence { data }),
        "RNA" => Value::RNA(bl_core::value::BioSequence { data }),
        // A DNA/RNA hybrid is neither; hand back the letters.
        "NA-hybrid" => Value::Str(data),
        _ => Value::Protein(bl_core::value::BioSequence { data }),
    }
}

fn builtin_pdb_chains(args: Vec<Value>) -> Result<Value> {
    let pdb_id = require_str(&args[0], "pdb_chains")?;
    // One record per polymer entity, each naming the chains that are copies
    // of it. The entry says which entities it has; guessing 1 to 10 stopped at
    // ten and reported an unknown entry as an empty list.
    let ids = api_call(&format!("pdb_chains(\"{pdb_id}\")"), || {
        PDB.with(|c| c.polymer_entity_ids(pdb_id))
    })?;
    let mut chains = Vec::new();
    for id in ids {
        let ent = api_call(&format!("pdb_chains(\"{pdb_id}\"): entity {id}"), || {
            PDB.with(|c| c.entity(pdb_id, id))
        })?;
        chains.push(pdb_entity_record(ent));
    }
    Ok(Value::List((chains).into()))
}

// ---------------------------------------------------------------------------
// PubMed builtins
// ---------------------------------------------------------------------------

fn builtin_pubmed_search(args: Vec<Value>) -> Result<Value> {
    let query = require_str(&args[0], "pubmed_search")?;
    let max = if args.len() > 1 {
        require_count(&args[1], "pubmed_search")? as usize
    } else {
        10
    };
    let result = api_call(&format!("pubmed_search(\"{query}\")"), || {
        NCBI.with(|c| c.search_pubmed(query, max))
    })?;
    let ids: Vec<Value> = result.ids.into_iter().map(Value::Str).collect();
    let mut map = RecordMap::new();
    map.insert("count".into(), Value::Int(result.count as i64));
    map.insert("ids".into(), Value::List((ids).into()));
    Ok(Value::Record((map).into()))
}

fn builtin_pubmed_abstract(args: Vec<Value>) -> Result<Value> {
    let pmid = require_str(&args[0], "pubmed_abstract")?;
    let text = api_call(&format!("pubmed_abstract(\"{pmid}\")"), || {
        NCBI.with(|c| c.efetch_text("pubmed", &[pmid], "abstract"))
    })?;
    Ok(Value::Str(text))
}

// ---------------------------------------------------------------------------
// Reactome builtins
// ---------------------------------------------------------------------------

fn builtin_reactome_search(args: Vec<Value>) -> Result<Value> {
    let query = require_str(&args[0], "reactome_search")?;
    let entries = api_call(&format!("reactome_search(\"{query}\")"), || {
        REACTOME.with(|c| c.search(query))
    })?;
    let items: Vec<Value> = entries
        .into_iter()
        .map(|e| {
            let mut map = RecordMap::new();
            map.insert("id".to_string(), Value::Str(e.id));
            map.insert("name".to_string(), Value::Str(e.name));
            map.insert("schema_class".to_string(), Value::Str(e.schema_class));
            map.insert("species".to_string(), Value::Str(e.species));
            Value::Record((map).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

fn builtin_reactome_pathways(args: Vec<Value>) -> Result<Value> {
    let gene = require_str(&args[0], "reactome_pathways")?;
    let species = if args.len() > 1 {
        require_str(&args[1], "reactome_pathways")?
    } else {
        "Homo sapiens"
    };
    let pathways = api_call(&format!("reactome_pathways(\"{gene}\")"), || {
        REACTOME.with(|c| c.pathways_for_gene(gene, species))
    })?;
    let items: Vec<Value> = pathways
        .into_iter()
        .map(|p| {
            let mut map = RecordMap::new();
            map.insert("id".to_string(), Value::Str(p.id));
            map.insert("name".to_string(), Value::Str(p.name));
            map.insert("species".to_string(), Value::Str(p.species));
            Value::Record((map).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

// ---------------------------------------------------------------------------
// GO builtins
// ---------------------------------------------------------------------------

fn builtin_go_term(args: Vec<Value>) -> Result<Value> {
    let go_id = require_str(&args[0], "go_term")?;
    let term = api_call(&format!("go_term(\"{go_id}\")"), || {
        GO.with(|c| c.term(go_id))
    })?;
    let mut map = RecordMap::new();
    map.insert("id".to_string(), Value::Str(term.id));
    map.insert("name".to_string(), Value::Str(term.name));
    map.insert("aspect".to_string(), Value::Str(term.aspect));
    map.insert("definition".to_string(), Value::Str(term.definition));
    map.insert("is_obsolete".to_string(), Value::Bool(term.is_obsolete));
    Ok(Value::Record((map).into()))
}

fn builtin_go_annotations(args: Vec<Value>) -> Result<Value> {
    let gene = require_str(&args[0], "go_annotations")?;
    let limit = if args.len() > 1 {
        require_count(&args[1], "go_annotations")? as usize
    } else {
        25
    };
    let annotations = api_call(&format!("go_annotations(\"{gene}\")"), || {
        GO.with(|c| c.annotations(gene, limit))
    })?;
    let items: Vec<Value> = annotations
        .into_iter()
        .map(|a| {
            let mut map = RecordMap::new();
            map.insert("go_id".to_string(), Value::Str(a.go_id));
            map.insert("go_name".to_string(), Value::Str(a.go_name));
            map.insert("aspect".to_string(), Value::Str(a.aspect));
            map.insert("evidence".to_string(), Value::Str(a.evidence));
            map.insert("gene_product_id".to_string(), Value::Str(a.gene_product_id));
            Value::Record((map).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

fn builtin_go_traversal(args: Vec<Value>, method: &str) -> Result<Value> {
    let go_id = require_str(&args[0], &format!("go_{method}"))?;
    let terms = match method {
        "children" => api_call(&format!("go_children(\"{go_id}\")"), || {
            GO.with(|c| c.children(go_id))
        })?,
        "parents" => api_call(&format!("go_parents(\"{go_id}\")"), || {
            GO.with(|c| c.parents(go_id))
        })?,
        "ancestors" => api_call(&format!("go_ancestors(\"{go_id}\")"), || {
            GO.with(|c| c.ancestors(go_id))
        })?,
        "descendants" => api_call(&format!("go_descendants(\"{go_id}\")"), || {
            GO.with(|c| c.descendants(go_id))
        })?,
        _ => unreachable!(),
    };
    let items: Vec<Value> = terms
        .into_iter()
        .map(|t| {
            let mut map = RecordMap::new();
            map.insert("id".to_string(), Value::Str(t.id));
            map.insert("name".to_string(), Value::Str(t.name));
            map.insert("aspect".to_string(), Value::Str(t.aspect));
            map.insert("definition".to_string(), Value::Str(t.definition));
            map.insert("is_obsolete".to_string(), Value::Bool(t.is_obsolete));
            Value::Record((map).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

// ---------------------------------------------------------------------------
// COSMIC builtins
// ---------------------------------------------------------------------------

fn builtin_cosmic_gene(args: Vec<Value>) -> Result<Value> {
    let gene = require_str(&args[0], "cosmic_gene")?;
    let mutations = with_cosmic(|c| c.search_gene(gene))?;
    let items: Vec<Value> = mutations
        .into_iter()
        .map(|m| {
            let mut map = RecordMap::new();
            map.insert("id".to_string(), Value::Str(m.id));
            map.insert("gene".to_string(), Value::Str(m.gene));
            map.insert("cds".to_string(), Value::Str(m.cds));
            map.insert("aa".to_string(), Value::Str(m.aa));
            map.insert("primary_site".to_string(), Value::Str(m.primary_site));
            map.insert("mutation_type".to_string(), Value::Str(m.mutation_type));
            map.insert("count".to_string(), Value::Int(m.count as i64));
            Value::Record((map).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

// ---------------------------------------------------------------------------
// NCBI Datasets builtins
// ---------------------------------------------------------------------------

fn builtin_datasets_gene(args: Vec<Value>) -> Result<Value> {
    let symbol = require_str(&args[0], "datasets_gene")?;
    let taxon = if args.len() > 1 {
        require_str(&args[1], "datasets_gene")?
    } else {
        "human"
    };
    let genes = api_call(&format!("datasets_gene(\"{symbol}\")"), || {
        NCBI_DATASETS.with(|c| c.gene_by_symbol(&[symbol], taxon))
    })?;
    let items: Vec<Value> = genes
        .into_iter()
        .map(|g| {
            let mut map = RecordMap::new();
            map.insert("gene_id".to_string(), Value::Str(g.gene_id));
            map.insert("symbol".to_string(), Value::Str(g.symbol));
            map.insert("description".to_string(), Value::Str(g.description));
            map.insert("taxname".to_string(), Value::Str(g.taxname));
            map.insert("chromosome".to_string(), Value::Str(g.chromosome));
            map.insert("gene_type".to_string(), Value::Str(g.gene_type));
            Value::Record((map).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

// ---------------------------------------------------------------------------
// BioContainers builtins
// ---------------------------------------------------------------------------

fn bc_image_uri(img: &bl_apis::biocontainers::ContainerImage) -> String {
    if img.registry_host.is_empty() {
        img.image_name.clone()
    } else {
        format!("{}/{}", img.registry_host, img.image_name)
    }
}

fn bc_tool_to_summary(t: &bl_apis::biocontainers::Tool) -> Value {
    let mut rec = RecordMap::new();
    rec.insert("name".into(), Value::Str(t.name.clone()));
    rec.insert("description".into(), Value::Str(t.description.clone()));
    rec.insert("organization".into(), Value::Str(t.organization.clone()));
    // Search and the popular list return repository names only; versions come
    // from the detail call. An empty list here therefore means "not fetched",
    // and saying 0 would claim the tool has no versions at all.
    let version_count = if t.versions.is_empty() {
        Value::Nil
    } else {
        Value::Int(t.versions.len() as i64)
    };
    rec.insert("version_count".into(), version_count);
    let latest = t.versions.first();
    rec.insert(
        "latest_version".into(),
        latest
            .map(|v| Value::Str(v.name.clone()))
            .unwrap_or(Value::Nil),
    );
    let latest_image = latest
        .and_then(|v| v.images.first())
        .map(|img| Value::Str(bc_image_uri(img)))
        .unwrap_or(Value::Nil);
    rec.insert("latest_image".into(), latest_image);
    Value::Record((rec).into())
}

fn builtin_biocontainers_search(args: Vec<Value>) -> Result<Value> {
    let query = require_str(&args[0], "biocontainers_search")?;
    let limit = if args.len() > 1 {
        require_count(&args[1], "biocontainers_search")? as usize
    } else {
        25
    };
    let tools = api_call(&format!("biocontainers_search(\"{query}\")"), || {
        BIOCONTAINERS.with(|c| c.search(query, limit))
    })?;
    let items: Vec<Value> = tools.iter().map(bc_tool_to_summary).collect();
    Ok(Value::List((items).into()))
}

fn builtin_biocontainers_popular(args: Vec<Value>) -> Result<Value> {
    let limit = if !args.is_empty() {
        require_count(&args[0], "biocontainers_popular")? as usize
    } else {
        20
    };
    let tools = api_call("biocontainers_popular()", || {
        BIOCONTAINERS.with(|c| c.popular(limit))
    })?;
    let items: Vec<Value> = tools.iter().map(bc_tool_to_summary).collect();
    Ok(Value::List((items).into()))
}

fn builtin_biocontainers_info(args: Vec<Value>) -> Result<Value> {
    let name = require_str(&args[0], "biocontainers_info")?;
    let tool = api_call(&format!("biocontainers_info(\"{name}\")"), || {
        BIOCONTAINERS.with(|c| c.tool_info(name))
    })?;
    Ok(bc_tool_to_info(&tool))
}

fn bc_tool_to_info(tool: &bl_apis::biocontainers::Tool) -> Value {
    let mut rec = RecordMap::new();
    rec.insert("name".into(), Value::Str(tool.name.clone()));
    rec.insert("description".into(), Value::Str(tool.description.clone()));
    rec.insert("organization".into(), Value::Str(tool.organization.clone()));
    rec.insert(
        "aliases".into(),
        Value::List(
            tool.aliases
                .iter()
                .map(|a| Value::Str(a.clone()))
                .collect::<Vec<_>>()
                .into(),
        ),
    );
    let versions: Vec<Value> = tool
        .versions
        .iter()
        .map(|v| {
            let mut vm = RecordMap::new();
            vm.insert("version".into(), Value::Str(v.name.clone()));
            let images: Vec<Value> = v
                .images
                .iter()
                .map(|img| {
                    let mut im = RecordMap::new();
                    im.insert("registry".into(), Value::Str(img.registry_host.clone()));
                    im.insert("image".into(), Value::Str(img.image_name.clone()));
                    im.insert("type".into(), Value::Str(img.image_type.clone()));
                    im.insert(
                        "size".into(),
                        img.size.map(|s| Value::Int(s as i64)).unwrap_or(Value::Nil),
                    );
                    Value::Record((im).into())
                })
                .collect();
            vm.insert("images".into(), Value::List((images).into()));
            Value::Record((vm).into())
        })
        .collect();
    rec.insert("versions".into(), Value::List((versions).into()));
    // The summary record from `biocontainers_search` carries these, and the
    // documented examples read them off `biocontainers_info` too. Leaving them
    // off meant every one of those examples died with "no field on record".
    rec.insert(
        "version_count".into(),
        Value::Int(tool.versions.len() as i64),
    );
    rec.insert(
        "latest_version".into(),
        tool.versions
            .first()
            .map(|v| Value::Str(v.name.clone()))
            .unwrap_or(Value::Nil),
    );
    rec.insert(
        "latest_image".into(),
        tool.versions
            .first()
            .and_then(|v| v.images.first())
            .map(|img| Value::Str(bc_image_uri(img)))
            .unwrap_or(Value::Nil),
    );
    Value::Record((rec).into())
}

fn builtin_biocontainers_versions(args: Vec<Value>) -> Result<Value> {
    let name = require_str(&args[0], "biocontainers_versions")?;
    let versions = api_call(&format!("biocontainers_versions(\"{name}\")"), || {
        BIOCONTAINERS.with(|c| c.tool_versions(name))
    })?;
    let items: Vec<Value> = versions
        .iter()
        .map(|v| {
            let mut vm = RecordMap::new();
            vm.insert("version".into(), Value::Str(v.name.clone()));
            let images: Vec<Value> = v
                .images
                .iter()
                .map(|img| Value::Str(bc_image_uri(img)))
                .collect();
            vm.insert("images".into(), Value::List((images).into()));
            Value::Record((vm).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

// ---------------------------------------------------------------------------
// nf-core builtins
// ---------------------------------------------------------------------------

fn pipeline_summary_to_value(p: &bl_apis::nfcore::PipelineSummary) -> Value {
    let mut rec = RecordMap::new();
    rec.insert("name".into(), Value::Str(p.name.clone()));
    rec.insert("description".into(), Value::Str(p.description.clone()));
    rec.insert("stars".into(), Value::Int(p.stargazers_count as i64));
    rec.insert(
        "topics".into(),
        Value::List(
            p.topics
                .iter()
                .map(|t| Value::Str(t.clone()))
                .collect::<Vec<_>>()
                .into(),
        ),
    );
    let latest = p
        .releases
        .first()
        .map(|r| Value::Str(r.tag_name.clone()))
        .unwrap_or(Value::Nil);
    rec.insert("latest_release".into(), latest);
    Value::Record((rec).into())
}

fn builtin_nfcore_list(args: Vec<Value>) -> Result<Value> {
    let sort_by = if !args.is_empty() {
        require_str(&args[0], "nfcore_list")?
    } else {
        "stars"
    };
    let limit = if args.len() > 1 {
        require_count(&args[1], "nfcore_list")? as usize
    } else {
        0 // 0 means no limit
    };

    let mut pipelines = api_call("nfcore_list()", || NFCORE.with(|c| c.list_pipelines()))?;

    match sort_by {
        "name" => pipelines.sort_by(|a, b| a.name.cmp(&b.name)),
        "release" => pipelines.sort_by(|a, b| {
            let a_date = a
                .releases
                .first()
                .map(|r| r.published_at.as_str())
                .unwrap_or("");
            let b_date = b
                .releases
                .first()
                .map(|r| r.published_at.as_str())
                .unwrap_or("");
            b_date.cmp(a_date)
        }),
        _ => pipelines.sort_by(|a, b| b.stargazers_count.cmp(&a.stargazers_count)),
    }

    if limit > 0 {
        pipelines.truncate(limit);
    }

    let items: Vec<Value> = pipelines.iter().map(pipeline_summary_to_value).collect();
    Ok(Value::List((items).into()))
}

fn builtin_nfcore_search(args: Vec<Value>) -> Result<Value> {
    let query = require_str(&args[0], "nfcore_search")?;
    let limit = if args.len() > 1 {
        require_count(&args[1], "nfcore_search")? as usize
    } else {
        0
    };

    let mut pipelines = api_call(&format!("nfcore_search(\"{query}\")"), || {
        NFCORE.with(|c| c.search_pipelines(query))
    })?;

    // Default sort by stars descending
    pipelines.sort_by(|a, b| b.stargazers_count.cmp(&a.stargazers_count));

    if limit > 0 {
        pipelines.truncate(limit);
    }

    let items: Vec<Value> = pipelines.iter().map(pipeline_summary_to_value).collect();
    Ok(Value::List((items).into()))
}

fn builtin_nfcore_info(args: Vec<Value>) -> Result<Value> {
    let name = require_str(&args[0], "nfcore_info")?;
    let detail = api_call(&format!("nfcore_info(\"{name}\")"), || {
        NFCORE.with(|c| c.pipeline_info(name))
    })?;

    let mut map = RecordMap::new();
    map.insert("name".into(), Value::Str(detail.name));
    map.insert("full_name".into(), Value::Str(detail.full_name));
    map.insert("description".into(), Value::Str(detail.description));
    map.insert("stars".into(), Value::Int(detail.stargazers_count as i64));
    map.insert("url".into(), Value::Str(detail.html_url));
    map.insert(
        "license".into(),
        detail
            .license
            .map(|l| Value::Str(l.spdx_id))
            .unwrap_or(Value::Nil),
    );
    map.insert(
        "topics".into(),
        Value::List(
            detail
                .topics
                .into_iter()
                .map(Value::Str)
                .collect::<Vec<_>>()
                .into(),
        ),
    );
    map.insert(
        "open_issues".into(),
        Value::Int(detail.open_issues_count as i64),
    );
    map.insert("created".into(), Value::Str(detail.created_at));
    map.insert("updated".into(), Value::Str(detail.updated_at));
    Ok(Value::Record((map).into()))
}

fn builtin_nfcore_releases(args: Vec<Value>) -> Result<Value> {
    let name = require_str(&args[0], "nfcore_releases")?;
    let releases = api_call(&format!("nfcore_releases(\"{name}\")"), || {
        NFCORE.with(|c| c.pipeline_releases(name))
    })?;

    let items: Vec<Value> = releases
        .into_iter()
        .map(|r| {
            let mut map = RecordMap::new();
            map.insert("tag".into(), Value::Str(r.tag_name));
            map.insert("published_at".into(), Value::Str(r.published_at));
            Value::Record((map).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

fn builtin_nfcore_params(args: Vec<Value>) -> Result<Value> {
    let name = require_str(&args[0], "nfcore_params")?;
    let params = api_call(&format!("nfcore_params(\"{name}\")"), || {
        NFCORE.with(|c| c.pipeline_params(name))
    })?;

    // Parse the nextflow_schema.json structure.
    // The schema has "definitions" (or "defs"/"$defs") containing parameter groups.
    // Each group has "properties" mapping param names to their schema.
    let schema = &params.schema;

    let defs = schema
        .get("definitions")
        .or_else(|| schema.get("defs"))
        .or_else(|| schema.get("$defs"));

    let Some(defs) = defs else {
        // No definitions found — return the raw schema as a nested Record
        return Ok(json_to_value(schema));
    };

    let Some(defs_obj) = defs.as_object() else {
        return Ok(json_to_value(schema));
    };

    let mut groups = RecordMap::new();
    for (group_name, group_val) in defs_obj {
        let Some(props) = group_val.get("properties").and_then(|p| p.as_object()) else {
            continue;
        };
        let mut param_list = Vec::new();
        for (param_name, param_val) in props {
            let mut rec = RecordMap::new();
            rec.insert("name".into(), Value::Str(param_name.clone()));
            rec.insert(
                "type".into(),
                Value::Str(param_val["type"].as_str().unwrap_or("string").to_string()),
            );
            rec.insert(
                "description".into(),
                Value::Str(
                    param_val["description"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                ),
            );
            rec.insert("default".into(), json_to_value(&param_val["default"]));
            param_list.push(Value::Record((rec).into()));
        }
        groups.insert(group_name.clone(), Value::List((param_list).into()));
    }
    Ok(Value::Record((groups).into()))
}

// ---------------------------------------------------------------------------
// Galaxy ToolShed builtins
// ---------------------------------------------------------------------------

fn galaxy_repo_to_value(r: &bl_apis::galaxy::Repository) -> Value {
    let mut rec = RecordMap::new();
    rec.insert("name".into(), Value::Str(r.name.clone()));
    rec.insert("owner".into(), Value::Str(r.owner.clone()));
    rec.insert("description".into(), Value::Str(r.description.clone()));
    rec.insert("downloads".into(), Value::Int(r.times_downloaded as i64));
    rec.insert("approved".into(), Value::Str(r.approved.clone()));
    rec.insert("last_updated".into(), Value::Str(r.last_updated.clone()));
    let url = if r.remote_repository_url.is_empty() {
        format!("https://toolshed.g2.bx.psu.edu/view/{}/{}", r.owner, r.name)
    } else {
        r.remote_repository_url.clone()
    };
    rec.insert("url".into(), Value::Str(url));
    Value::Record((rec).into())
}

fn builtin_galaxy_search(args: Vec<Value>) -> Result<Value> {
    let query = require_str(&args[0], "galaxy_search")?;
    let limit = if args.len() > 1 {
        require_count(&args[1], "galaxy_search")? as usize
    } else {
        25
    };
    let repos = api_call(&format!("galaxy_search(\"{query}\")"), || {
        GALAXY.with(|c| c.search(query, limit))
    })?;
    let items: Vec<Value> = repos.iter().map(galaxy_repo_to_value).collect();
    Ok(Value::List((items).into()))
}

fn builtin_galaxy_popular(args: Vec<Value>) -> Result<Value> {
    let limit = if !args.is_empty() {
        require_count(&args[0], "galaxy_popular")? as usize
    } else {
        20
    };
    let repos = api_call("galaxy_popular()", || GALAXY.with(|c| c.popular(limit)))?;
    let items: Vec<Value> = repos.iter().map(galaxy_repo_to_value).collect();
    Ok(Value::List((items).into()))
}

fn builtin_galaxy_categories(_args: Vec<Value>) -> Result<Value> {
    let cats = api_call("galaxy_categories()", || GALAXY.with(|c| c.categories()))?;
    let items: Vec<Value> = cats
        .iter()
        .map(|cat| {
            let mut rec = RecordMap::new();
            rec.insert("name".into(), Value::Str(cat.name.clone()));
            rec.insert("description".into(), Value::Str(cat.description.clone()));
            Value::Record((rec).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

fn builtin_galaxy_tool(args: Vec<Value>) -> Result<Value> {
    let owner = require_str(&args[0], "galaxy_tool")?;
    let name = require_str(&args[1], "galaxy_tool")?;
    let repo = api_call(&format!("galaxy_tool(\"{owner}\", \"{name}\")"), || {
        GALAXY.with(|c| c.repository_info(owner, name))
    })?;
    let mut rec = RecordMap::new();
    rec.insert("name".into(), Value::Str(repo.name.clone()));
    rec.insert("owner".into(), Value::Str(repo.owner.clone()));
    rec.insert("description".into(), Value::Str(repo.description.clone()));
    rec.insert("downloads".into(), Value::Int(repo.times_downloaded as i64));
    rec.insert("approved".into(), Value::Str(repo.approved.clone()));
    let url = if repo.remote_repository_url.is_empty() {
        format!(
            "https://toolshed.g2.bx.psu.edu/view/{}/{}",
            repo.owner, repo.name
        )
    } else {
        repo.remote_repository_url.clone()
    };
    rec.insert("url".into(), Value::Str(url));
    rec.insert("created".into(), Value::Str(repo.create_time.clone()));
    rec.insert("last_updated".into(), Value::Str(repo.last_updated.clone()));
    Ok(Value::Record((rec).into()))
}

// ---------------------------------------------------------------------------
// Config: api_endpoints()
// ---------------------------------------------------------------------------

fn builtin_api_endpoints() -> Result<Value> {
    use bl_apis::config::resolve_url;
    let mut rec = RecordMap::new();
    rec.insert(
        "ncbi".into(),
        Value::Str(resolve_url(
            "ncbi",
            "https://eutils.ncbi.nlm.nih.gov/entrez/eutils",
        )),
    );
    rec.insert(
        "ensembl".into(),
        Value::Str(resolve_url("ensembl", "https://rest.ensembl.org")),
    );
    rec.insert(
        "uniprot".into(),
        Value::Str(resolve_url("uniprot", "https://rest.uniprot.org")),
    );
    rec.insert(
        "ucsc".into(),
        Value::Str(resolve_url("ucsc", "https://api.genome.ucsc.edu")),
    );
    rec.insert(
        "biomart".into(),
        Value::Str(resolve_url("biomart", bl_apis::biomart::DEFAULT_URL)),
    );
    rec.insert(
        "kegg".into(),
        Value::Str(resolve_url("kegg", "https://rest.kegg.jp")),
    );
    rec.insert(
        "string_db".into(),
        Value::Str(resolve_url("string_db", "https://string-db.org/api")),
    );
    rec.insert(
        "pdb_data".into(),
        Value::Str(resolve_url(
            "pdb_data",
            "https://data.rcsb.org/rest/v1/core",
        )),
    );
    rec.insert(
        "pdb_search".into(),
        Value::Str(resolve_url(
            "pdb_search",
            "https://search.rcsb.org/rcsbsearch/v2/query",
        )),
    );
    rec.insert(
        "reactome".into(),
        Value::Str(resolve_url(
            "reactome",
            "https://reactome.org/ContentService",
        )),
    );
    rec.insert(
        "go".into(),
        Value::Str(resolve_url("go", "https://www.ebi.ac.uk/QuickGO/services")),
    );
    rec.insert(
        "cosmic".into(),
        Value::Str(resolve_url("cosmic", "https://cancer.sanger.ac.uk/api/v1")),
    );
    rec.insert(
        "ncbi_datasets".into(),
        Value::Str(resolve_url(
            "ncbi_datasets",
            "https://api.ncbi.nlm.nih.gov/datasets/v2",
        )),
    );
    rec.insert(
        "nfcore_catalog".into(),
        Value::Str(resolve_url(
            "nfcore_catalog",
            "https://nf-co.re/pipelines.json",
        )),
    );
    rec.insert(
        "nfcore_github".into(),
        Value::Str(resolve_url("nfcore_github", "https://api.github.com")),
    );
    rec.insert(
        "biocontainers".into(),
        Value::Str(resolve_url("biocontainers", "https://quay.io/api/v1")),
    );
    rec.insert(
        "galaxy_toolshed".into(),
        Value::Str(resolve_url(
            "galaxy_toolshed",
            "https://toolshed.g2.bx.psu.edu",
        )),
    );
    rec.insert(
        "geo".into(),
        Value::Str(resolve_url(
            "ncbi_eutils",
            "https://eutils.ncbi.nlm.nih.gov/entrez/eutils",
        )),
    );
    rec.insert(
        "cbioportal".into(),
        Value::Str(resolve_url("cbioportal", "https://www.cbioportal.org/api")),
    );
    rec.insert(
        "gnomad".into(),
        Value::Str(resolve_url(
            "gnomad",
            "https://gnomad.broadinstitute.org/api",
        )),
    );
    rec.insert(
        "gtex".into(),
        Value::Str(resolve_url("gtex", "https://gtexportal.org/api/v2")),
    );
    rec.insert(
        "opentargets".into(),
        Value::Str(resolve_url(
            "opentargets",
            "https://api.platform.opentargets.org/api/v4/graphql",
        )),
    );
    rec.insert(
        "clinvar".into(),
        Value::Str(resolve_url(
            "ncbi_eutils",
            "https://eutils.ncbi.nlm.nih.gov/entrez/eutils",
        )),
    );
    Ok(Value::Record((rec).into()))
}

// ---------------------------------------------------------------------------
// Utility builtins
// ---------------------------------------------------------------------------

/// `bio_icon(name)` — Return BioIcons search URL and category info for an icon keyword.
fn builtin_bio_icon(args: Vec<Value>) -> Result<Value> {
    let name = require_str(&args[0], "bio_icon")?;
    let encoded = name.replace(' ', "+");
    let url = format!("https://bioicons.com/?search={encoded}");

    let categories = vec![
        "cell_biology",
        "chemistry",
        "genetics",
        "microbiology",
        "molecular_biology",
        "neuroscience",
        "oncology",
        "organisms",
        "physiology",
        "safety_symbols",
        "tissues",
        "equipment",
    ];

    let mut map = RecordMap::new();
    map.insert("name".into(), Value::Str(name.to_string()));
    map.insert("url".into(), Value::Str(url));
    map.insert(
        "categories".into(),
        Value::List(
            categories
                .into_iter()
                .map(|c| Value::Str(c.into()))
                .collect::<Vec<_>>()
                .into(),
        ),
    );
    map.insert(
        "tip".into(),
        Value::Str("Visit the URL to browse and download SVG icons".into()),
    );
    Ok(Value::Record((map).into()))
}

// ---------------------------------------------------------------------------
// GEO builtins
// ---------------------------------------------------------------------------

fn geo_series_to_value(s: &bl_apis::geo::GeoSeries) -> Value {
    let mut map = RecordMap::new();
    map.insert("accession".into(), Value::Str(s.accession.clone()));
    map.insert("title".into(), Value::Str(s.title.clone()));
    map.insert("summary".into(), Value::Str(s.summary.clone()));
    map.insert("organism".into(), Value::Str(s.organism.clone()));
    map.insert("n_samples".into(), Value::Int(s.n_samples as i64));
    map.insert("platform".into(), Value::Str(s.platform.clone()));
    map.insert(
        "pubmed_ids".into(),
        Value::List(
            s.pubmed_ids
                .iter()
                .map(|id| Value::Str(id.clone()))
                .collect::<Vec<_>>()
                .into(),
        ),
    );
    Value::Record((map).into())
}

fn builtin_geo_search(args: Vec<Value>) -> Result<Value> {
    let query = require_str(&args[0], "geo_search")?;
    let max = if args.len() > 1 {
        require_count(&args[1], "geo_search")? as usize
    } else {
        20
    };
    let results = api_call(&format!("geo_search(\"{query}\")"), || {
        GEO.with(|c| c.search(query, max))
    })?;
    Ok(Value::List(
        results
            .iter()
            .map(geo_series_to_value)
            .collect::<Vec<_>>()
            .into(),
    ))
}

fn builtin_geo_series(args: Vec<Value>) -> Result<Value> {
    let acc = require_str(&args[0], "geo_series")?;
    let series = api_call(&format!("geo_series(\"{acc}\")"), || {
        GEO.with(|c| c.series(acc))
    })?;
    Ok(geo_series_to_value(&series))
}

fn builtin_geo_samples(args: Vec<Value>) -> Result<Value> {
    let acc = require_str(&args[0], "geo_samples")?;
    let max = if args.len() > 1 {
        require_count(&args[1], "geo_samples")? as usize
    } else {
        50
    };
    let samples = api_call(&format!("geo_samples(\"{acc}\")"), || {
        GEO.with(|c| c.samples(acc, max))
    })?;
    let items: Vec<Value> = samples
        .into_iter()
        .map(|s| {
            let mut map = RecordMap::new();
            map.insert("accession".into(), Value::Str(s.accession));
            map.insert("title".into(), Value::Str(s.title));
            map.insert("source".into(), Value::Str(s.source));
            map.insert("organism".into(), Value::Str(s.organism));
            map.insert(
                "characteristics".into(),
                Value::List(
                    s.characteristics
                        .into_iter()
                        .map(Value::Str)
                        .collect::<Vec<_>>()
                        .into(),
                ),
            );
            Value::Record((map).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

fn builtin_geo_platforms(args: Vec<Value>) -> Result<Value> {
    let organism = require_str(&args[0], "geo_platforms")?;
    let max = if args.len() > 1 {
        require_count(&args[1], "geo_platforms")? as usize
    } else {
        20
    };
    let platforms = api_call(&format!("geo_platforms(\"{organism}\")"), || {
        GEO.with(|c| c.platforms(organism, max))
    })?;
    let items: Vec<Value> = platforms
        .into_iter()
        .map(|p| {
            let mut map = RecordMap::new();
            map.insert("accession".into(), Value::Str(p.accession));
            map.insert("title".into(), Value::Str(p.title));
            map.insert("organism".into(), Value::Str(p.organism));
            map.insert("technology".into(), Value::Str(p.technology));
            map.insert("n_samples".into(), Value::Int(p.n_samples as i64));
            Value::Record((map).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

// ---------------------------------------------------------------------------
// cBioPortal builtins
// ---------------------------------------------------------------------------

fn builtin_cbio_studies(args: Vec<Value>) -> Result<Value> {
    let keyword = if !args.is_empty() {
        Some(require_str(&args[0], "cbio_studies")?)
    } else {
        None
    };
    let studies = api_call("cbio_studies()", || CBIOPORTAL.with(|c| c.studies(keyword)))?;
    let items: Vec<Value> = studies
        .into_iter()
        .map(|s| {
            let mut map = RecordMap::new();
            map.insert("study_id".into(), Value::Str(s.study_id));
            map.insert("name".into(), Value::Str(s.name));
            map.insert("description".into(), Value::Str(s.description));
            map.insert("cancer_type".into(), Value::Str(s.cancer_type));
            map.insert("reference_genome".into(), Value::Str(s.reference_genome));
            map.insert("n_samples".into(), Value::Int(s.n_samples as i64));
            Value::Record((map).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

fn builtin_cbio_mutations(args: Vec<Value>) -> Result<Value> {
    let study_id = require_str(&args[0], "cbio_mutations")?;
    let gene = require_str(&args[1], "cbio_mutations")?;
    let muts = api_call(
        &format!("cbio_mutations(\"{study_id}\", \"{gene}\")"),
        || CBIOPORTAL.with(|c| c.mutations(study_id, gene)),
    )?;
    let items: Vec<Value> = muts
        .into_iter()
        .map(|m| {
            let mut map = RecordMap::new();
            map.insert("sample_id".into(), Value::Str(m.sample_id));
            map.insert("gene".into(), Value::Str(m.gene));
            map.insert("protein_change".into(), Value::Str(m.protein_change));
            map.insert("mutation_type".into(), Value::Str(m.mutation_type));
            map.insert("chromosome".into(), Value::Str(m.chromosome));
            map.insert("start_position".into(), Value::Int(m.start_position));
            map.insert("ref_allele".into(), Value::Str(m.ref_allele));
            map.insert("alt_allele".into(), Value::Str(m.alt_allele));
            map.insert(
                "variant_classification".into(),
                Value::Str(m.variant_classification),
            );
            Value::Record((map).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

fn builtin_cbio_clinical(args: Vec<Value>) -> Result<Value> {
    let study_id = require_str(&args[0], "cbio_clinical")?;
    let data = api_call(&format!("cbio_clinical(\"{study_id}\")"), || {
        CBIOPORTAL.with(|c| c.clinical_data(study_id))
    })?;
    let items: Vec<Value> = data
        .into_iter()
        .map(|d| {
            let mut map = RecordMap::new();
            map.insert("sample_id".into(), Value::Str(d.sample_id));
            map.insert("patient_id".into(), Value::Str(d.patient_id));
            map.insert("attribute".into(), Value::Str(d.attribute));
            map.insert("value".into(), Value::Str(d.value));
            Value::Record((map).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

fn builtin_cbio_expression(args: Vec<Value>) -> Result<Value> {
    let study_id = require_str(&args[0], "cbio_expression")?;
    let gene = require_str(&args[1], "cbio_expression")?;
    let max = if args.len() > 2 {
        require_count(&args[2], "cbio_expression")? as usize
    } else {
        500
    };
    let expr = api_call(
        &format!("cbio_expression(\"{study_id}\", \"{gene}\")"),
        || CBIOPORTAL.with(|c| c.gene_expression(study_id, gene, max)),
    )?;
    let items: Vec<Value> = expr
        .into_iter()
        .map(|e| {
            let mut map = RecordMap::new();
            map.insert("sample_id".into(), Value::Str(e.sample_id));
            map.insert("gene".into(), Value::Str(e.gene));
            map.insert("value".into(), Value::Float(e.value));
            Value::Record((map).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

// ---------------------------------------------------------------------------
// gnomAD builtins
// ---------------------------------------------------------------------------

fn gnomad_variant_to_value(v: &bl_apis::gnomad::GnomadVariant) -> Value {
    let mut map = RecordMap::new();
    map.insert("variant_id".into(), Value::Str(v.variant_id.clone()));
    map.insert("chrom".into(), Value::Str(v.chrom.clone()));
    map.insert("pos".into(), Value::Int(v.pos as i64));
    map.insert("ref".into(), Value::Str(v.ref_allele.clone()));
    map.insert("alt".into(), Value::Str(v.alt_allele.clone()));
    map.insert("af".into(), Value::Float(v.af));
    map.insert("ac".into(), Value::Int(v.ac as i64));
    map.insert("an".into(), Value::Int(v.an as i64));
    map.insert("n_homozygotes".into(), Value::Int(v.n_homozygotes as i64));
    map.insert("consequence".into(), Value::Str(v.consequence.clone()));
    map.insert("lof".into(), Value::Str(v.lof.clone()));
    map.insert("gene".into(), Value::Str(v.gene.clone()));
    map.insert("dataset".into(), Value::Str(v.dataset.clone()));
    Value::Record((map).into())
}

fn builtin_gnomad_variant(args: Vec<Value>) -> Result<Value> {
    let variant_id = require_str(&args[0], "gnomad_variant")?;
    let dataset = if args.len() > 1 {
        require_str(&args[1], "gnomad_variant")?
    } else {
        "gnomad_r4"
    };
    let v = api_call(&format!("gnomad_variant(\"{variant_id}\")"), || {
        GNOMAD.with(|c| c.variant(variant_id, dataset))
    })?;
    Ok(gnomad_variant_to_value(&v))
}

fn builtin_gnomad_gene(args: Vec<Value>) -> Result<Value> {
    let gene = require_str(&args[0], "gnomad_gene")?;
    let dataset = if args.len() > 1 {
        require_str(&args[1], "gnomad_gene")?
    } else {
        "gnomad_r4"
    };
    let result = api_call(&format!("gnomad_gene(\"{gene}\")"), || {
        GNOMAD.with(|c| c.gene_variants(gene, dataset))
    })?;
    let mut map = RecordMap::new();
    map.insert("gene_id".into(), Value::Str(result.gene_id));
    map.insert("gene_name".into(), Value::Str(result.gene_name));
    map.insert(
        "variants".into(),
        Value::List(
            result
                .variants
                .iter()
                .map(gnomad_variant_to_value)
                .collect::<Vec<_>>()
                .into(),
        ),
    );
    Ok(Value::Record((map).into()))
}

fn builtin_gnomad_populations(args: Vec<Value>) -> Result<Value> {
    let variant_id = require_str(&args[0], "gnomad_populations")?;
    let dataset = if args.len() > 1 {
        require_str(&args[1], "gnomad_populations")?
    } else {
        "gnomad_r4"
    };
    let pops = api_call(&format!("gnomad_populations(\"{variant_id}\")"), || {
        GNOMAD.with(|c| c.variant_populations(variant_id, dataset))
    })?;
    let items: Vec<Value> = pops
        .into_iter()
        .map(|p| {
            let mut map = RecordMap::new();
            map.insert("population".into(), Value::Str(p.population));
            map.insert("af".into(), Value::Float(p.af));
            map.insert("ac".into(), Value::Int(p.ac as i64));
            map.insert("an".into(), Value::Int(p.an as i64));
            map.insert("n_homozygotes".into(), Value::Int(p.n_homozygotes as i64));
            Value::Record((map).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

// ---------------------------------------------------------------------------
// GTEx builtins
// ---------------------------------------------------------------------------

fn builtin_gtex_tissues(_args: Vec<Value>) -> Result<Value> {
    let tissues = api_call("gtex_tissues()", || GTEX.with(|c| c.tissues()))?;
    let items: Vec<Value> = tissues
        .into_iter()
        .map(|t| {
            let mut map = RecordMap::new();
            map.insert("tissue_id".into(), Value::Str(t.tissue_id));
            map.insert("tissue_name".into(), Value::Str(t.tissue_name));
            map.insert("tissue_site".into(), Value::Str(t.tissue_site));
            map.insert("sample_count".into(), Value::Int(t.sample_count as i64));
            map.insert("color_hex".into(), Value::Str(t.color_hex));
            Value::Record((map).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

fn gtex_expr_to_value(e: &bl_apis::gtex::TissueExpression) -> Value {
    let mut map = RecordMap::new();
    map.insert("gencode_id".into(), Value::Str(e.gencode_id.clone()));
    map.insert("gene_symbol".into(), Value::Str(e.gene_symbol.clone()));
    map.insert("tissue_id".into(), Value::Str(e.tissue_id.clone()));
    map.insert("median".into(), Value::Float(e.median));
    map.insert("unit".into(), Value::Str(e.unit.clone()));
    map.insert("dataset_id".into(), Value::Str(e.dataset_id.clone()));
    Value::Record((map).into())
}

fn builtin_gtex_expression(args: Vec<Value>) -> Result<Value> {
    let gene_id = require_str(&args[0], "gtex_expression")?;
    let expr = api_call(&format!("gtex_expression(\"{gene_id}\")"), || {
        GTEX.with(|c| c.expression(gene_id))
    })?;
    Ok(Value::List(
        expr.iter()
            .map(gtex_expr_to_value)
            .collect::<Vec<_>>()
            .into(),
    ))
}

fn builtin_gtex_top_tissues(args: Vec<Value>) -> Result<Value> {
    let gene_id = require_str(&args[0], "gtex_top_tissues")?;
    let top_n = if args.len() > 1 {
        require_count(&args[1], "gtex_top_tissues")? as usize
    } else {
        10
    };
    let expr = api_call(&format!("gtex_top_tissues(\"{gene_id}\")"), || {
        GTEX.with(|c| c.top_expressed_tissues(gene_id, top_n))
    })?;
    Ok(Value::List(
        expr.iter()
            .map(gtex_expr_to_value)
            .collect::<Vec<_>>()
            .into(),
    ))
}

fn builtin_gtex_eqtls(args: Vec<Value>) -> Result<Value> {
    let gene_id = require_str(&args[0], "gtex_eqtls")?;
    let tissue = require_str(&args[1], "gtex_eqtls")?;
    let eqtls = api_call(&format!("gtex_eqtls(\"{gene_id}\", \"{tissue}\")"), || {
        GTEX.with(|c| c.eqtls(gene_id, tissue))
    })?;
    let items: Vec<Value> = eqtls.into_iter().map(gtex_eqtl_to_value).collect();
    Ok(Value::List((items).into()))
}

fn gtex_eqtl_to_value(e: bl_apis::gtex::EqtlRecord) -> Value {
    let mut map = RecordMap::new();
    map.insert("gencode_id".into(), Value::Str(e.gencode_id));
    map.insert("gene_symbol".into(), Value::Str(e.gene_symbol));
    map.insert("tissue_id".into(), Value::Str(e.tissue_id));
    map.insert("variant_id".into(), Value::Str(e.variant_id));
    map.insert("rs_id".into(), Value::Str(e.rs_id));
    map.insert("chr".into(), Value::Str(e.chr));
    map.insert("pos".into(), Value::Int(e.pos as i64));
    map.insert("nes".into(), Value::Float(e.nes));
    // Nil, not a made-up number, when GTEx reports none.
    let optional = |v: Option<f64>| v.map(Value::Float).unwrap_or(Value::Nil);
    map.insert("p_value".into(), optional(e.p_value));
    map.insert("q_value".into(), optional(e.q_value));
    Value::Record((map).into())
}

// ---------------------------------------------------------------------------
// Open Targets builtins
// ---------------------------------------------------------------------------

fn builtin_ot_target(args: Vec<Value>) -> Result<Value> {
    let gene_id = require_str(&args[0], "ot_target")?;
    let info = api_call(&format!("ot_target(\"{gene_id}\")"), || {
        OPENTARGETS.with(|c| c.target(gene_id))
    })?;
    let mut map = RecordMap::new();
    map.insert("id".into(), Value::Str(info.id));
    map.insert("approved_symbol".into(), Value::Str(info.approved_symbol));
    map.insert("approved_name".into(), Value::Str(info.approved_name));
    map.insert("biotype".into(), Value::Str(info.biotype));
    map.insert("chromosome".into(), Value::Str(info.chromosome));
    map.insert("description".into(), Value::Str(info.description));
    Ok(Value::Record((map).into()))
}

fn builtin_ot_associations(args: Vec<Value>) -> Result<Value> {
    let gene_id = require_str(&args[0], "ot_associations")?;
    let max = if args.len() > 1 {
        require_count(&args[1], "ot_associations")? as usize
    } else {
        20
    };
    let assocs = api_call(&format!("ot_associations(\"{gene_id}\")"), || {
        OPENTARGETS.with(|c| c.disease_associations(gene_id, max))
    })?;
    let items: Vec<Value> = assocs
        .into_iter()
        .map(|a| {
            let mut map = RecordMap::new();
            map.insert("disease_id".into(), Value::Str(a.disease_id));
            map.insert("disease_name".into(), Value::Str(a.disease_name));
            map.insert("score".into(), Value::Float(a.score));
            map.insert("datatypes_score".into(), Value::Float(a.datatypes_score));
            Value::Record((map).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

fn builtin_ot_drugs(args: Vec<Value>) -> Result<Value> {
    let gene_id = require_str(&args[0], "ot_drugs")?;
    let drugs = api_call(&format!("ot_drugs(\"{gene_id}\")"), || {
        OPENTARGETS.with(|c| c.drugs(gene_id))
    })?;
    let items: Vec<Value> = drugs
        .into_iter()
        .map(|d| {
            let mut map = RecordMap::new();
            map.insert("id".into(), Value::Str(d.id));
            map.insert("name".into(), Value::Str(d.name));
            map.insert("molecule_type".into(), Value::Str(d.molecule_type));
            map.insert(
                "max_phase".into(),
                Value::Int(d.max_clinical_trial_phase as i64),
            );
            map.insert("max_stage".into(), Value::Str(d.max_clinical_stage));
            map.insert("indication".into(), Value::Str(d.indication));
            Value::Record((map).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

fn builtin_ot_safety(args: Vec<Value>) -> Result<Value> {
    let gene_id = require_str(&args[0], "ot_safety")?;
    let events = api_call(&format!("ot_safety(\"{gene_id}\")"), || {
        OPENTARGETS.with(|c| c.safety(gene_id))
    })?;
    let items: Vec<Value> = events
        .into_iter()
        .map(|e| {
            let mut map = RecordMap::new();
            map.insert("event".into(), Value::Str(e.event));
            map.insert(
                "effects".into(),
                Value::List(
                    e.effects
                        .into_iter()
                        .map(Value::Str)
                        .collect::<Vec<_>>()
                        .into(),
                ),
            );
            map.insert(
                "sources".into(),
                Value::List(
                    e.sources
                        .into_iter()
                        .map(Value::Str)
                        .collect::<Vec<_>>()
                        .into(),
                ),
            );
            Value::Record((map).into())
        })
        .collect();
    Ok(Value::List((items).into()))
}

// ---------------------------------------------------------------------------
// ClinVar builtins
// ---------------------------------------------------------------------------

fn clinvar_variant_to_value(v: &bl_apis::clinvar::ClinVarVariant) -> Value {
    let mut map = RecordMap::new();
    map.insert("uid".into(), Value::Str(v.uid.clone()));
    map.insert(
        "variation_name".into(),
        Value::Str(v.variation_name.clone()),
    );
    map.insert("gene".into(), Value::Str(v.gene.clone()));
    map.insert(
        "clinical_significance".into(),
        Value::Str(v.clinical_significance.clone()),
    );
    map.insert("review_status".into(), Value::Str(v.review_status.clone()));
    map.insert(
        "conditions".into(),
        Value::List(
            v.conditions
                .iter()
                .map(|s| Value::Str(s.clone()))
                .collect::<Vec<_>>()
                .into(),
        ),
    );
    map.insert(
        "accessions".into(),
        Value::List(
            v.accessions
                .iter()
                .map(|s| Value::Str(s.clone()))
                .collect::<Vec<_>>()
                .into(),
        ),
    );
    Value::Record((map).into())
}

fn builtin_clinvar_search(args: Vec<Value>) -> Result<Value> {
    let query = require_str(&args[0], "clinvar_search")?;
    let max = if args.len() > 1 {
        require_count(&args[1], "clinvar_search")? as usize
    } else {
        20
    };
    let variants = api_call(&format!("clinvar_search(\"{query}\")"), || {
        CLINVAR.with(|c| c.search(query, max))
    })?;
    Ok(Value::List(
        variants
            .iter()
            .map(clinvar_variant_to_value)
            .collect::<Vec<_>>()
            .into(),
    ))
}

fn builtin_clinvar_variant(args: Vec<Value>) -> Result<Value> {
    let variation_id = require_str(&args[0], "clinvar_variant")?;
    let v = api_call(&format!("clinvar_variant(\"{variation_id}\")"), || {
        CLINVAR.with(|c| c.variant(variation_id))
    })?;
    Ok(clinvar_variant_to_value(&v))
}

fn builtin_clinvar_gene(args: Vec<Value>) -> Result<Value> {
    let gene = require_str(&args[0], "clinvar_gene")?;
    let max = if args.len() > 1 {
        require_count(&args[1], "clinvar_gene")? as usize
    } else {
        20
    };
    let variants = api_call(&format!("clinvar_gene(\"{gene}\")"), || {
        CLINVAR.with(|c| c.gene_variants(gene, max))
    })?;
    Ok(Value::List(
        variants
            .iter()
            .map(clinvar_variant_to_value)
            .collect::<Vec<_>>()
            .into(),
    ))
}

fn builtin_clinvar_pathogenic(args: Vec<Value>) -> Result<Value> {
    let gene = require_str(&args[0], "clinvar_pathogenic")?;
    let max = if args.len() > 1 {
        require_count(&args[1], "clinvar_pathogenic")? as usize
    } else {
        20
    };
    let variants = api_call(&format!("clinvar_pathogenic(\"{gene}\")"), || {
        CLINVAR.with(|c| c.pathogenic(gene, max))
    })?;
    Ok(Value::List(
        variants
            .iter()
            .map(clinvar_variant_to_value)
            .collect::<Vec<_>>()
            .into(),
    ))
}

/// `paper_score(query, db?)` — Search PubMed and return study metadata with quality indicators.
///
/// If the first argument looks like a numeric PMID, fetches that paper directly.
/// Otherwise searches PubMed for the query and summarizes the top result.
/// A paper's DOI, bare. PubMed lists it under `articleids`; `elocationid`
/// holds it only for some papers, prefixed with "doi: ", and holds a
/// publisher's own ID for others.
fn doi_from_summary(fields: &serde_json::Map<String, serde_json::Value>) -> String {
    let listed = fields
        .get("articleids")
        .and_then(|ids| ids.as_array())
        .into_iter()
        .flatten()
        .find(|id| id["idtype"].as_str() == Some("doi"))
        .and_then(|id| id["value"].as_str());
    let located = fields
        .get("elocationid")
        .and_then(|v| v.as_str())
        .and_then(|text| text.strip_prefix("doi:"));
    listed.or(located).unwrap_or("").trim().to_string()
}

fn builtin_paper_score(args: Vec<Value>) -> Result<Value> {
    // The database is used for the search and for the summary. It used to be
    // used for the search alone, so an ID found in another database was then
    // looked up in PubMed, where the same number is a different paper.
    let db = if args.len() > 1 {
        require_str(&args[1], "paper_score")?
    } else {
        "pubmed"
    };
    // Determine PMID: either directly given as Int/numeric string, or search first
    let pmid = match &args[0] {
        Value::Int(n) => n.to_string(),
        Value::Str(s) if s.chars().all(|c| c.is_ascii_digit()) && !s.is_empty() => s.clone(),
        Value::Str(query) => {
            // Search for the query, take the top result
            let result = api_call(&format!("paper_score: esearch({db}, \"{query}\")"), || {
                NCBI.with(|c| c.esearch(db, query, 1))
            })?;
            if result.ids.is_empty() {
                return Err(BioLangError::runtime(
                    ErrorKind::IOError,
                    format!("paper_score(): no results found for \"{query}\""),
                    None,
                ));
            }
            result.ids.into_iter().next().unwrap()
        }
        other => {
            return Err(BioLangError::type_error(
                format!(
                    "paper_score() requires Int (PMID) or Str (query), got {}",
                    other.type_of()
                ),
                None,
            ));
        }
    };

    // Fetch summary for this PMID
    let summaries = api_call(&format!("paper_score: esummary({db}, {pmid})"), || {
        NCBI.with(|c| c.esummary(db, &[pmid.as_str()]))
    })?;

    if summaries.is_empty() {
        return Err(BioLangError::runtime(
            ErrorKind::IOError,
            format!("paper_score(): no summary found for PMID {pmid}"),
            None,
        ));
    }

    let doc = &summaries[0];
    let fields = &doc.fields;

    // Extract metadata
    let title = fields
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let source = fields
        .get("source")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let pub_date = fields
        .get("pubdate")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let doi = doi_from_summary(fields);

    // Authors list
    let authors: Vec<Value> = fields
        .get("authors")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|a| a.get("name").and_then(|n| n.as_str()))
                .map(|s| Value::Str(s.to_string()))
                .collect()
        })
        .unwrap_or_default();

    // Publication types
    let pub_types: Vec<Value> = fields
        .get("pubtype")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str())
                .map(|s| Value::Str(s.to_string()))
                .collect()
        })
        .unwrap_or_default();

    // Quality indicators: scan title and pub_types for study design keywords
    let title_lower = title.to_lowercase();
    let pub_types_lower: Vec<String> = pub_types
        .iter()
        .filter_map(|v| {
            if let Value::Str(s) = v {
                Some(s.to_lowercase())
            } else {
                None
            }
        })
        .collect();
    let combined = format!("{} {}", title_lower, pub_types_lower.join(" "));

    let quality_keywords = [
        "meta-analysis",
        "systematic review",
        "randomized",
        "randomised",
        "cohort",
        "case-control",
        "double-blind",
        "placebo-controlled",
        "prospective",
        "retrospective",
        "cross-sectional",
        "longitudinal",
        "multicenter",
        "multicentre",
        "genome-wide",
        "gwas",
        "clinical trial",
        "sample size",
        "n =",
    ];

    let indicators: Vec<Value> = quality_keywords
        .iter()
        .filter(|kw| combined.contains(**kw))
        .map(|kw| Value::Str(kw.to_string()))
        .collect();

    let mut map = RecordMap::new();
    map.insert("pmid".into(), Value::Str(pmid));
    map.insert("title".into(), Value::Str(title));
    map.insert("journal".into(), Value::Str(source));
    map.insert("pub_date".into(), Value::Str(pub_date));
    map.insert("doi".into(), Value::Str(doi));
    map.insert("authors".into(), Value::List((authors).into()));
    map.insert("pub_types".into(), Value::List((pub_types).into()));
    map.insert(
        "quality_indicators".into(),
        Value::List((indicators).into()),
    );
    Ok(Value::Record((map).into()))
}

#[cfg(test)]
mod api_record_tests {
    use super::*;

    fn field(record: &Value, key: &str) -> Value {
        match record {
            Value::Record(map) => map
                .get(key)
                .cloned()
                .unwrap_or_else(|| panic!("no field {key}")),
            other => panic!("expected a record, got {other:?}"),
        }
    }

    // GTEx sends no q-value, and a p-value only when it has one. Filling the
    // gap with 1.0 made every eQTL look non-significant.
    #[test]
    fn an_eqtl_without_a_p_value_reports_nil_not_one() {
        let eqtl: bl_apis::gtex::EqtlRecord = serde_json::from_value(serde_json::json!({
            "snpId": "rs143515166",
            "variantId": "chr5_96506318_T_TGTTTTA_b38",
            "geneSymbol": "ERAP2",
            "chromosome": "chr5",
            "nes": -0.2
        }))
        .unwrap();
        let rec = gtex_eqtl_to_value(eqtl);
        assert!(matches!(field(&rec, "p_value"), Value::Nil));
        assert!(matches!(field(&rec, "q_value"), Value::Nil));
    }

    #[test]
    fn an_eqtl_keeps_the_p_value_it_was_given() {
        let eqtl: bl_apis::gtex::EqtlRecord = serde_json::from_value(serde_json::json!({
            "snpId": "rs1846418",
            "pValue": 0.0000901069,
            "chromosome": "chr5",
            "nes": -0.182006
        }))
        .unwrap();
        let rec = gtex_eqtl_to_value(eqtl);
        assert!(
            matches!(field(&rec, "p_value"), Value::Float(p) if (p - 0.0000901069).abs() < 1e-15)
        );
        assert!(matches!(field(&rec, "rs_id"), Value::Str(s) if s == "rs1846418"));
        assert!(matches!(field(&rec, "chr"), Value::Str(s) if s == "chr5"));
    }

    // api_endpoints() listed a BioMart host the client did not use.
    #[test]
    fn api_endpoints_reports_the_biomart_url_the_client_uses() {
        let endpoints = builtin_api_endpoints().unwrap();
        let expected = bl_apis::config::resolve_url("biomart", bl_apis::biomart::DEFAULT_URL);
        assert!(matches!(field(&endpoints, "biomart"), Value::Str(u) if u == expected));
    }
}

#[cfg(test)]
mod biocontainers_record_tests {
    use super::*;
    use bl_apis::biocontainers::{ContainerImage, Tool, ToolVersion};

    fn tool(versions: Vec<ToolVersion>) -> Tool {
        Tool {
            id: "samtools".into(),
            name: "samtools".into(),
            description: "Tools for SAM/BAM".into(),
            organization: "biocontainers".into(),
            pulls: 0.0,
            versions,
            aliases: vec![],
        }
    }

    fn version(name: &str) -> ToolVersion {
        ToolVersion {
            id: name.into(),
            name: name.into(),
            meta_version: None,
            images: vec![ContainerImage {
                registry_host: "quay.io".into(),
                image_name: format!("biocontainers/samtools:{name}"),
                image_type: "Docker".into(),
                size: None,
            }],
        }
    }

    fn field(record: &Value, key: &str) -> Value {
        match record {
            Value::Record(map) => map
                .get(key)
                .cloned()
                .unwrap_or_else(|| panic!("no field {key}")),
            other => panic!("expected a record, got {other:?}"),
        }
    }

    // Issue #40: a search hit carries no versions because search does not fetch
    // them. Reporting 0 said the tool has none, when samtools has 141.
    #[test]
    fn a_search_hit_without_versions_reports_them_as_not_fetched() {
        let hit = bc_tool_to_summary(&tool(vec![]));
        assert!(matches!(field(&hit, "version_count"), Value::Nil));
        assert!(matches!(field(&hit, "latest_version"), Value::Nil));
        assert!(matches!(field(&hit, "latest_image"), Value::Nil));
    }

    #[test]
    fn a_summary_with_versions_counts_them() {
        let hit = bc_tool_to_summary(&tool(vec![version("1.19"), version("1.18")]));
        assert!(matches!(field(&hit, "version_count"), Value::Int(2)));
        assert!(matches!(field(&hit, "latest_version"), Value::Str(v) if v == "1.19"));
    }

    // Issue #40: every key of a search hit is also on the info record, so code
    // written against one works on the other.
    #[test]
    fn the_info_record_has_every_key_of_a_search_hit() {
        let t = tool(vec![version("1.19")]);
        let (hit, info) = (bc_tool_to_summary(&t), bc_tool_to_info(&t));
        let (Value::Record(hit), Value::Record(info)) = (hit, info) else {
            panic!("expected records");
        };
        for key in hit.keys() {
            assert!(info.contains_key(key), "info lacks {key}");
        }
        assert!(
            matches!(info.get("latest_image"), Some(Value::Str(i)) if i == "quay.io/biocontainers/samtools:1.19")
        );
    }

    // The info call does fetch versions, so there an empty list is a real zero.
    #[test]
    fn the_info_record_counts_zero_versions_as_zero() {
        let info = bc_tool_to_info(&tool(vec![]));
        assert!(matches!(field(&info, "version_count"), Value::Int(0)));
    }
}

#[cfg(test)]
mod audit_tests {
    use super::*;

    fn fields(json: serde_json::Value) -> serde_json::Map<String, serde_json::Value> {
        json.as_object().unwrap().clone()
    }

    #[test]
    fn a_doi_is_returned_bare_wherever_pubmed_keeps_it() {
        // PMID 33057194, as esummary returns it.
        let both = fields(serde_json::json!({
            "elocationid": "doi: 10.1038/s41586-020-2832-5",
            "articleids": [
                { "idtype": "pmc", "value": "PMC7116826" },
                { "idtype": "doi", "value": "10.1038/s41586-020-2832-5" }
            ]
        }));
        assert_eq!(doi_from_summary(&both), "10.1038/s41586-020-2832-5");

        let listed_only = fields(serde_json::json!({
            "elocationid": "",
            "articleids": [{ "idtype": "doi", "value": "10.1000/xyz" }]
        }));
        assert_eq!(doi_from_summary(&listed_only), "10.1000/xyz");

        let prefixed_only = fields(serde_json::json!({ "elocationid": "doi: 10.1000/abc" }));
        assert_eq!(doi_from_summary(&prefixed_only), "10.1000/abc");

        let publisher_id =
            fields(serde_json::json!({ "elocationid": "pii: S0092-8674(20)30820-6" }));
        assert_eq!(doi_from_summary(&publisher_id), "");
    }

    #[test]
    fn a_pdb_sequence_has_the_type_of_its_polymer() {
        assert!(matches!(polymer_sequence("DNA", "ttag"), Value::DNA(s) if s.data == "TTAG"));
        assert!(matches!(polymer_sequence("RNA", "UUAG"), Value::RNA(_)));
        assert!(matches!(
            polymer_sequence("Protein", "MKV"),
            Value::Protein(_)
        ));
        assert!(matches!(
            polymer_sequence("NA-hybrid", "ACGU"),
            Value::Str(_)
        ));
    }
}

#[cfg(test)]
mod stale_summary_tests {
    use super::summarize_stale;

    fn stale(service: &str, age_secs: u64) -> bl_apis::StaleUse {
        bl_apis::StaleUse {
            service: service.into(),
            url: format!("https://{service}/x"),
            age_secs,
            reason: "network error: timed out".into(),
        }
    }

    #[test]
    fn a_run_with_no_cached_answers_says_nothing() {
        assert_eq!(summarize_stale(&[]), None);
    }

    #[test]
    fn the_closing_line_counts_answers_and_names_each_service_once() {
        let line = summarize_stale(&[
            stale("eutils.ncbi.nlm.nih.gov", 3 * 86_400),
            stale("eutils.ncbi.nlm.nih.gov", 3 * 86_400),
            stale("rest.uniprot.org", 7200),
        ])
        .unwrap();
        assert_eq!(
            line,
            concat!(
                "3 answers came from an expired cache because the service could not be reached: ",
                "eutils.ncbi.nlm.nih.gov, 3 days old; rest.uniprot.org, 2 hours old"
            )
        );
        let one = summarize_stale(&[stale("rest.ensembl.org", 120)]).unwrap();
        assert!(one.starts_with("1 answer came"), "{one}");
    }
}

#[cfg(test)]
mod api_request_tests {
    use super::*;

    fn record(pairs: &[(&str, Value)]) -> Value {
        let mut map = RecordMap::new();
        for (k, v) in pairs {
            map.insert(k.to_string(), v.clone());
        }
        Value::Record(map.into())
    }

    #[test]
    fn query_values_are_percent_encoded_and_nil_is_left_out() {
        let query = record(&[
            ("term", Value::Str("BRCA1[sym] AND human".into())),
            ("retmax", Value::Int(5)),
            ("skip", Value::Nil),
        ]);
        let url = url_with_query("https://x.org/esearch", Some(&query), "api_get").unwrap();
        assert!(url.starts_with("https://x.org/esearch?"), "{url}");
        assert!(url.contains("term=BRCA1%5Bsym%5D%20AND%20human"), "{url}");
        assert!(url.contains("retmax=5"), "{url}");
        assert!(!url.contains("skip"), "{url}");
    }

    #[test]
    fn a_url_that_already_has_a_query_is_extended() {
        let query = record(&[(
            "id",
            Value::List(vec![Value::Str("1".into()), Value::Int(2)].into()),
        )]);
        let url = url_with_query("https://x.org/a?db=gene", Some(&query), "api_get").unwrap();
        assert_eq!(url, "https://x.org/a?db=gene&id=1%2C2");
        assert_eq!(
            url_with_query("https://x.org/a", None, "api_get").unwrap(),
            "https://x.org/a"
        );
    }

    #[test]
    fn unknown_options_and_wrong_answer_kinds_are_errors() {
        let args = vec![
            Value::Str("https://x.org".into()),
            record(&[("retries", Value::Int(1))]),
        ];
        let error = builtin_api_get(args).unwrap_err();
        assert!(
            error.to_string().contains("unknown option retries"),
            "{error}"
        );
        let args = vec![
            Value::Str("https://x.org".into()),
            record(&[("as", Value::Str("xml".into()))]),
        ];
        let error = builtin_api_get(args).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("\"json\", \"text\" or \"fasta\""),
            "{error}"
        );
    }

    #[test]
    fn url_encode_keeps_unreserved_characters_and_encodes_the_rest_as_utf8() {
        let encoded =
            call_apis_builtin("url_encode", vec![Value::Str("a b/é~_.-".into())]).unwrap();
        assert_eq!(encoded, Value::Str("a%20b%2F%C3%A9~_.-".into()));
    }

    #[test]
    fn a_timeout_must_be_a_positive_number_of_seconds() {
        let args = vec![
            Value::Str("https://x.org".into()),
            record(&[("timeout", Value::Int(0))]),
        ];
        let error = builtin_api_get(args).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("timeout must be a positive number of seconds"),
            "{error}"
        );
    }

    #[test]
    fn a_nil_query_adds_nothing() {
        assert_eq!(
            url_with_query("https://x.org/a", Some(&Value::Nil), "api_get").unwrap(),
            "https://x.org/a"
        );
    }

    #[test]
    fn the_progress_line_names_the_host() {
        assert_eq!(
            url_host("https://rest.ensembl.org/lookup/id/X?a=1"),
            "rest.ensembl.org"
        );
        assert_eq!(
            url_host("eutils.ncbi.nlm.nih.gov"),
            "eutils.ncbi.nlm.nih.gov"
        );
    }

    #[test]
    fn api_check_raises_the_clients_error() {
        let answer = record(&[("result", Value::Nil)]);
        let args = vec![
            answer,
            Value::Str("NCBI".into()),
            Value::Str("summaries".into()),
            Value::List(vec![Value::Str("result".into())].into()),
        ];
        let error = builtin_api_check(args).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("NCBI's answer for summaries has no result"),
            "{error}"
        );
    }
}

#[cfg(test)]
mod apis_autoload_tests {
    use crate::interpreter::{Interpreter, APIS_EXPORTS};
    use bl_core::span::Span;
    use bl_core::value::Value;

    #[test]
    fn the_package_is_compiled_in_with_its_function_names() {
        assert!(APIS_EXPORTS.contains(&"ncbi_gene"));
        assert!(APIS_EXPORTS.contains(&"uniprot_entry"));
        assert!(
            APIS_EXPORTS.windows(2).all(|pair| pair[0] < pair[1]),
            "sorted"
        );
    }

    #[test]
    fn a_package_function_is_found_without_an_import() {
        let mut interp = Interpreter::new();
        // The package's own function, written in BioLang, not a builtin.
        let found = interp.autoload("ncbi_gene", Span::default());
        assert!(matches!(found, Some(Value::Function(_))), "{found:?}");
        // A name the package does not define is left alone.
        assert!(interp
            .autoload("not_a_package_function", Span::default())
            .is_none());
    }
}

#[cfg(test)]
mod apis_copy_tests {
    use crate::interpreter::{apis_copy_is_older, APIS_VERSION};

    /// A copy of the package at `version`, and the path its entry resolves to.
    fn installed(version: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let pkg = dir.path().join("apis");
        std::fs::create_dir_all(pkg.join("src")).unwrap();
        std::fs::write(
            pkg.join("biolang.toml"),
            format!("[package]\nname = \"apis\"\nversion = \"{version}\"\n"),
        )
        .unwrap();
        std::fs::write(pkg.join("src/mod.bl"), "").unwrap();
        let entry = pkg.join("src/mod.bl");
        (dir, entry)
    }

    #[test]
    fn an_installed_copy_is_passed_over_only_when_it_is_older() {
        assert!(!APIS_VERSION.is_empty());
        let (_old, old_entry) = installed("0.0.1");
        assert!(apis_copy_is_older("apis", &old_entry));
        assert!(apis_copy_is_older("apis/src/ncbi", &old_entry));
        let (_same, same_entry) = installed(APIS_VERSION);
        assert!(!apis_copy_is_older("apis", &same_entry));
        let (_new, new_entry) = installed("99.0.0");
        assert!(!apis_copy_is_older("apis", &new_entry));
        // Another package is never second-guessed.
        assert!(!apis_copy_is_older("statistics", &old_entry));
    }
}
