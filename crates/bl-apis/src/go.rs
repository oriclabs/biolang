//! Gene Ontology client via EBI QuickGO.
//!
//! Term lookup, annotations, slimming.
//! API docs: <https://www.ebi.ac.uk/QuickGO/api/index.html>

use serde::{Deserialize, Serialize};

use crate::client::BaseClient;
use crate::config;
use crate::error::{ApiError, Result};

fn base_url() -> String {
    config::resolve_url("go", "https://www.ebi.ac.uk/QuickGO/services")
}

/// Gene Ontology (EBI QuickGO) client.
pub struct GoClient {
    base: BaseClient,
}

// ---------------------------------------------------------------------------
// Response types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoTermInfo {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub aspect: String,
    #[serde(default)]
    pub definition: String,
    #[serde(default)]
    pub is_obsolete: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Annotation {
    #[serde(default, alias = "goId")]
    pub go_id: String,
    #[serde(default, alias = "goName")]
    pub go_name: String,
    #[serde(default, alias = "goAspect")]
    pub aspect: String,
    #[serde(default, alias = "goEvidence")]
    pub evidence: String,
    #[serde(default)]
    pub qualifier: String,
    #[serde(default, alias = "geneProductId")]
    pub gene_product_id: String,
    #[serde(default)]
    pub symbol: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlimResult {
    pub go_id: String,
    #[serde(default)]
    pub mapped_to: Vec<String>,
}

// ---------------------------------------------------------------------------
// Implementation
// ---------------------------------------------------------------------------

impl GoClient {
    pub fn new() -> Self {
        GoClient {
            base: BaseClient::new(),
        }
    }

    pub fn with_client(base: BaseClient) -> Self {
        GoClient { base }
    }

    /// Look up a GO term by ID (e.g. "GO:0008150").
    pub fn term(&self, go_id: &str) -> Result<GoTermInfo> {
        let base = base_url();
        let url = format!("{base}/ontology/go/terms/{go_id}");
        let json = self
            .base
            .get_json_with_headers(&url, &[("Accept", "application/json")])?;

        let results = json["results"].as_array().ok_or_else(|| ApiError::Parse {
            context: "GO term".into(),
            source: "missing results".into(),
        })?;

        let item = results.first().ok_or_else(|| ApiError::Parse {
            context: "GO term".into(),
            source: format!("no term found for {go_id}"),
        })?;

        Ok(parse_term(item))
    }

    /// Get GO annotations for a gene product.
    ///
    /// `gene` is a gene product ID (a UniProt accession such as P04637, or an
    /// ID with its database, such as UniProtKB:P04637), or a human gene
    /// symbol, which is looked up as the reviewed human UniProt entry with
    /// that gene name. QuickGO takes only IDs: a symbol got HTTP 400.
    pub fn annotations(&self, gene: &str, limit: usize) -> Result<Vec<Annotation>> {
        let gene = gene.trim();
        let accession;
        let gene = if is_gene_product_id(gene) {
            gene
        } else {
            let uniprot = config::resolve_url("uniprot", "https://rest.uniprot.org");
            let found = self.base.get_json(&symbol_lookup_url(&uniprot, gene))?;
            accession = found["results"][0]["primaryAccession"]
                .as_str()
                .map(String::from)
                .ok_or_else(|| ApiError::Format {
                    service: "UniProt".into(),
                    what: "entry for that gene".into(),
                    missing: Vec::new(),
                    said: Some(format!(
                        "no reviewed human entry has the gene name '{gene}'; give a UniProt accession such as P04637"
                    )),
                })?;
            accession.as_str()
        };
        let base = base_url();
        let url = annotations_url(&base, gene, limit);
        let json = self
            .base
            .get_json_with_headers(&url, &[("Accept", "application/json")])?;

        let results = json["results"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .map(|item| Annotation {
                        go_id: item["goId"].as_str().unwrap_or_default().to_string(),
                        go_name: item["goName"].as_str().unwrap_or_default().to_string(),
                        aspect: item["goAspect"].as_str().unwrap_or_default().to_string(),
                        evidence: item["goEvidence"].as_str().unwrap_or_default().to_string(),
                        qualifier: item["qualifier"].as_str().unwrap_or_default().to_string(),
                        gene_product_id: item["geneProductId"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string(),
                        symbol: item["symbol"].as_str().unwrap_or_default().to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(results)
    }

    /// Search GO terms by text query.
    pub fn search(&self, query: &str) -> Result<Vec<GoTermInfo>> {
        let base = base_url();
        let url = format!("{base}/ontology/go/search?query={query}&limit=25");
        let json = self
            .base
            .get_json_with_headers(&url, &[("Accept", "application/json")])?;

        let results = json["results"]
            .as_array()
            .map(|arr| arr.iter().map(parse_term).collect())
            .unwrap_or_default();
        Ok(results)
    }

    /// Get child terms of a GO term.
    pub fn children(&self, go_id: &str) -> Result<Vec<GoTermInfo>> {
        let base = base_url();
        let url = format!("{base}/ontology/go/terms/{go_id}/children");
        let json = self
            .base
            .get_json_with_headers(&url, &[("Accept", "application/json")])?;

        let results = json["results"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .flat_map(|item| {
                        item["children"]
                            .as_array()
                            .map(|kids| kids.iter().map(parse_term).collect::<Vec<_>>())
                            .unwrap_or_default()
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(results)
    }

    /// Look up several GO terms by ID.
    pub fn terms(&self, go_ids: &[String]) -> Result<Vec<GoTermInfo>> {
        let base = base_url();
        let mut terms = Vec::with_capacity(go_ids.len());
        // A term can have thousands of descendants; the IDs travel in the URL.
        for batch in go_ids.chunks(TERMS_PER_REQUEST) {
            let url = format!("{base}/ontology/go/terms/{}", batch.join(","));
            let json = self
                .base
                .get_json_with_headers(&url, &[("Accept", "application/json")])?;
            if let Some(results) = json["results"].as_array() {
                terms.extend(results.iter().map(parse_term));
            }
        }
        Ok(terms)
    }

    /// Get the direct parents of a GO term (one `is_a` or `part_of` step up).
    pub fn parents(&self, go_id: &str) -> Result<Vec<GoTermInfo>> {
        // QuickGO has no parents endpoint; the term's ancestor graph has the
        // edges, and the ones leaving the term itself are its parents.
        let base = base_url();
        let url = format!("{base}/ontology/go/terms/graph?startIds={go_id}");
        let json = self
            .base
            .get_json_with_headers(&url, &[("Accept", "application/json")])?;
        self.terms(&direct_parent_ids(&json, go_id))
    }

    /// Get all ancestor terms of a GO term (transitive).
    pub fn ancestors(&self, go_id: &str) -> Result<Vec<GoTermInfo>> {
        self.related(go_id, "ancestors")
    }

    /// Get all descendant terms of a GO term (transitive).
    pub fn descendants(&self, go_id: &str) -> Result<Vec<GoTermInfo>> {
        self.related(go_id, "descendants")
    }

    /// `relation` is "ancestors" or "descendants". The endpoint answers with
    /// the queried term and a list of related IDs, which still need resolving.
    fn related(&self, go_id: &str, relation: &str) -> Result<Vec<GoTermInfo>> {
        let base = base_url();
        let url = format!("{base}/ontology/go/terms/{go_id}/{relation}");
        let json = self
            .base
            .get_json_with_headers(&url, &[("Accept", "application/json")])?;
        self.terms(&related_ids(&json, relation, go_id))
    }

    /// Map GO terms to a slim set.
    pub fn slim(&self, go_ids: &[&str], slim_set: &str) -> Result<Vec<SlimResult>> {
        let base = base_url();
        let ids = go_ids.join(",");
        let url = format!("{base}/ontology/go/slim/{ids}?slimsToIds={slim_set}");
        let json = self
            .base
            .get_json_with_headers(&url, &[("Accept", "application/json")])?;

        let results = json["results"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .map(|item| {
                        let mapped: Vec<String> = item["slimsFromId"]
                            .as_array()
                            .map(|a| {
                                a.iter()
                                    .filter_map(|v| v.as_str().map(String::from))
                                    .collect()
                            })
                            .unwrap_or_default();
                        SlimResult {
                            go_id: item["slimsToIds"].as_str().unwrap_or_default().to_string(),
                            mapped_to: mapped,
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(results)
    }
}

impl Default for GoClient {
    fn default() -> Self {
        Self::new()
    }
}

const TERMS_PER_REQUEST: usize = 100;

/// A UniProt accession (P04637, A0A024R161, with or without an isoform
/// suffix such as -2), or any ID with its database prefix, which QuickGO
/// takes as written. Anything else is a gene symbol.
fn is_gene_product_id(id: &str) -> bool {
    if id.contains(':') {
        return true;
    }
    let accession = id.split_once('-').map_or(id, |(head, _)| head).as_bytes();
    let upper_or_digit = |b: &u8| b.is_ascii_uppercase() || b.is_ascii_digit();
    match accession {
        // [OPQ][0-9][A-Z0-9]{3}[0-9]
        [first, second, middle @ .., last] if accession.len() == 6 && b"OPQ".contains(first) => {
            second.is_ascii_digit() && middle.iter().all(upper_or_digit) && last.is_ascii_digit()
        }
        // [A-NR-Z][0-9]([A-Z][A-Z0-9]{2}[0-9]){1,2}
        [first, second, rest @ ..]
            if (rest.len() == 4 || rest.len() == 8)
                && first.is_ascii_uppercase()
                && !b"OPQ".contains(first)
                && second.is_ascii_digit() =>
        {
            rest.chunks(4).all(|block| {
                block[0].is_ascii_uppercase()
                    && block[1..3].iter().all(upper_or_digit)
                    && block[3].is_ascii_digit()
            })
        }
        _ => false,
    }
}

/// The UniProt search for the reviewed human entry with gene name `symbol`.
fn symbol_lookup_url(uniprot: &str, symbol: &str) -> String {
    let query = format!("gene_exact:{symbol} AND organism_id:9606 AND reviewed:true");
    format!(
        "{uniprot}/uniprotkb/search?query={}&fields=accession&format=json&size=1",
        crate::client::percent_encode(&query)
    )
}

fn annotations_url(base: &str, gene: &str, limit: usize) -> String {
    // QuickGO leaves goName null unless it is asked for.
    format!("{base}/annotation/search?geneProductId={gene}&limit={limit}&includeFields=goName")
}

/// IDs listed under `key` ("ancestors" or "descendants") for `go_id`.
///
/// The list includes the term itself, which is neither.
fn related_ids(json: &serde_json::Value, key: &str, go_id: &str) -> Vec<String> {
    let mut ids = Vec::new();
    for result in json["results"].as_array().into_iter().flatten() {
        for id in result[key].as_array().into_iter().flatten() {
            if let Some(id) = id.as_str() {
                if id != go_id && !ids.iter().any(|seen| seen == id) {
                    ids.push(id.to_string());
                }
            }
        }
    }
    ids
}

/// IDs of the terms `go_id` points at directly in a `/terms/graph` response.
fn direct_parent_ids(graph: &serde_json::Value, go_id: &str) -> Vec<String> {
    let mut ids = Vec::new();
    for result in graph["results"].as_array().into_iter().flatten() {
        for edge in result["edges"].as_array().into_iter().flatten() {
            let is_parent_edge = edge["subject"].as_str() == Some(go_id)
                && matches!(edge["predicate"].as_str(), Some("is_a" | "part_of"));
            if let (true, Some(parent)) = (is_parent_edge, edge["object"].as_str()) {
                if !ids.iter().any(|seen| seen == parent) {
                    ids.push(parent.to_string());
                }
            }
        }
    }
    ids
}

fn parse_term(item: &serde_json::Value) -> GoTermInfo {
    GoTermInfo {
        id: item["id"].as_str().unwrap_or_default().to_string(),
        name: item["name"].as_str().unwrap_or_default().to_string(),
        aspect: item["aspect"].as_str().unwrap_or_default().to_string(),
        definition: item["definition"]["text"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        is_obsolete: item["isObsolete"].as_bool().unwrap_or(false),
    }
}

#[cfg(test)]
mod gene_product_tests {
    use super::*;

    // QuickGO takes gene product IDs; a symbol was refused with HTTP 400.
    #[test]
    fn accessions_and_prefixed_ids_go_to_quickgo_as_they_are() {
        for id in [
            "P04637",
            "A0A024R161",
            "P04637-2",
            "UniProtKB:P04637",
            "ComplexPortal:CPX-1",
        ] {
            assert!(is_gene_product_id(id), "{id}");
        }
        for symbol in ["TP53", "A1BG", "BRCA1", "MYC", "C9orf72", "Trp53"] {
            assert!(!is_gene_product_id(symbol), "{symbol}");
        }
    }

    #[test]
    fn a_symbol_is_looked_up_as_a_reviewed_human_uniprot_entry() {
        let url = symbol_lookup_url("https://u", "TP53");
        assert_eq!(
            url,
            "https://u/uniprotkb/search?query=gene_exact%3ATP53%20AND%20organism_id%3A9606%20AND%20reviewed%3Atrue&fields=accession&format=json&size=1"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_term_full() {
        let json: serde_json::Value = serde_json::from_str(
            r#"{
                "id": "GO:0008150",
                "name": "biological_process",
                "aspect": "biological_process",
                "definition": {"text": "A biological process represents..."},
                "isObsolete": false
            }"#,
        )
        .unwrap();
        let term = parse_term(&json);
        assert_eq!(term.id, "GO:0008150");
        assert_eq!(term.name, "biological_process");
        assert_eq!(term.aspect, "biological_process");
        assert!(term.definition.starts_with("A biological"));
        assert!(!term.is_obsolete);
    }

    // `/terms/GO:0006915/ancestors` as QuickGO returns it: one result, the
    // term that was asked about, carrying the related IDs as a plain list
    // (which includes the term itself). Reading `results` as the answer gave
    // back the queried term and nothing else.
    #[test]
    fn related_ids_come_from_the_nested_list_not_the_result_itself() {
        let json: serde_json::Value = serde_json::from_str(
            r#"{"numberOfHits":1,"results":[{"id":"GO:0006915","isObsolete":false,
                "name":"apoptotic process",
                "definition":{"text":"A programmed cell death process which begins when a cell receives an internal or external signal."},
                "aspect":"biological_process",
                "ancestors":["GO:0008150","GO:0008219","GO:0006915","GO:0012501","GO:0009987"]}],
                "pageInfo":null}"#,
        )
        .unwrap();
        assert_eq!(
            related_ids(&json, "ancestors", "GO:0006915"),
            vec!["GO:0008150", "GO:0008219", "GO:0012501", "GO:0009987"]
        );
        assert!(related_ids(&json, "descendants", "GO:0006915").is_empty());
    }

    // `/terms/graph?startIds=GO:0006915` as QuickGO returns it. Only the edge
    // that starts at the term itself names a direct parent.
    #[test]
    fn direct_parents_are_the_objects_of_the_terms_own_edges() {
        let json: serde_json::Value = serde_json::from_str(
            r#"{"numberOfHits":1,"results":[{"edges":[
                {"subject":"GO:0006915","predicate":"is_a","object":"GO:0012501"},
                {"subject":"GO:0009987","predicate":"is_a","object":"GO:0008150"},
                {"subject":"GO:0012501","predicate":"is_a","object":"GO:0008219"},
                {"subject":"GO:0008219","predicate":"is_a","object":"GO:0009987"}],
                "vertices":[{"id":"GO:0008219","label":"cell death"},
                {"id":"GO:0008150","label":"biological_process"},
                {"id":"GO:0006915","label":"apoptotic process"},
                {"id":"GO:0009987","label":"cellular process"},
                {"id":"GO:0012501","label":"programmed cell death"}]}],"pageInfo":null}"#,
        )
        .unwrap();
        assert_eq!(direct_parent_ids(&json, "GO:0006915"), vec!["GO:0012501"]);
    }

    // The nucleolus's own edges from `/terms/graph?startIds=GO:0005730`, plus
    // a `regulates` edge, which relates two terms without making one a parent.
    #[test]
    fn direct_parents_follow_is_a_and_part_of_only() {
        let json = serde_json::json!({"numberOfHits": 1, "results": [{"edges": [
            {"subject": "GO:0005730", "predicate": "part_of", "object": "GO:0031981"},
            {"subject": "GO:0005730", "predicate": "is_a", "object": "GO:0043232"},
            {"subject": "GO:0005730", "predicate": "regulates", "object": "GO:0000001"}
        ], "vertices": []}], "pageInfo": null});
        assert_eq!(
            direct_parent_ids(&json, "GO:0005730"),
            vec!["GO:0031981", "GO:0043232"]
        );
    }

    // QuickGO leaves `goName` null unless it is asked for.
    #[test]
    fn annotation_search_asks_for_the_term_name() {
        let url = annotations_url("https://www.ebi.ac.uk/QuickGO/services", "P04637", 5);
        assert!(url.contains("geneProductId=P04637"), "{url}");
        assert!(url.contains("limit=5"), "{url}");
        assert!(url.contains("includeFields=goName"), "{url}");
    }

    #[test]
    fn test_parse_term_obsolete() {
        let json: serde_json::Value =
            serde_json::from_str(r#"{"id": "GO:0000001", "name": "old term", "isObsolete": true}"#)
                .unwrap();
        let term = parse_term(&json);
        assert!(term.is_obsolete);
    }

    #[test]
    fn test_parse_term_minimal() {
        let json: serde_json::Value = serde_json::from_str(r#"{}"#).unwrap();
        let term = parse_term(&json);
        assert_eq!(term.id, "");
        assert_eq!(term.name, "");
        assert!(!term.is_obsolete);
    }

    #[test]
    fn test_go_term_info_serde() {
        let term = GoTermInfo {
            id: "GO:0005634".into(),
            name: "nucleus".into(),
            aspect: "cellular_component".into(),
            definition: "A membrane-bounded organelle...".into(),
            is_obsolete: false,
        };
        let json = serde_json::to_string(&term).unwrap();
        let back: GoTermInfo = serde_json::from_str(&json).unwrap();
        assert_eq!(back.id, "GO:0005634");
    }

    #[test]
    fn test_parse_term_long_definition() {
        let long_def = "A ".repeat(5000);
        let json: serde_json::Value = serde_json::from_str(&format!(
            r#"{{"id": "GO:0000001", "name": "test", "definition": {{"text": "{}"}}}}"#,
            long_def
        ))
        .unwrap();
        let term = parse_term(&json);
        assert_eq!(term.id, "GO:0000001");
        assert_eq!(term.definition.len(), long_def.len());
    }

    #[test]
    fn test_parse_term_definition_as_string() {
        // When definition is a plain string instead of {"text": ...}
        let json: serde_json::Value = serde_json::from_str(
            r#"{"id": "GO:0000002", "name": "test", "definition": "plain string"}"#,
        )
        .unwrap();
        let term = parse_term(&json);
        assert_eq!(term.id, "GO:0000002");
        // definition["text"] on a string value returns Null, so definition defaults to ""
        assert_eq!(term.definition, "");
    }
}
