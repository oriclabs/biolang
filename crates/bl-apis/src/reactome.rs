//! Reactome Content Service client.
//!
//! Pathway search, gene-to-pathway mapping, events.
//! API docs: <https://reactome.org/ContentService/>

use serde::{Deserialize, Serialize};

use crate::client::{require, BaseClient};
use crate::config;
use crate::error::{ApiError, Result};

/// Strip the highlight markup Reactome wraps around matched search terms.
///
/// `/search/query` returns names like
/// `<span class="highlighting" >Apoptosis</span>`, so anything printing the
/// name — a table, a report — showed raw HTML. Only the search endpoint does
/// this; the lookup endpoints return clean names.
fn strip_highlight(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut in_tag = false;
    for ch in value.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.trim().to_string()
}

fn base_url() -> String {
    config::resolve_url("reactome", "https://reactome.org/ContentService")
}

/// Reactome Content Service client.
pub struct ReactomeClient {
    base: BaseClient,
}

// ---------------------------------------------------------------------------
// Response types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReactomeEntry {
    #[serde(default, alias = "stId")]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default, alias = "schemaClass")]
    pub schema_class: String,
    #[serde(default)]
    pub species: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pathway {
    #[serde(default, alias = "stId")]
    pub id: String,
    #[serde(default, alias = "displayName")]
    pub name: String,
    #[serde(default)]
    pub species: String,
    #[serde(default, alias = "isInDisease")]
    pub is_disease: bool,
    #[serde(default, alias = "isInferred")]
    pub is_inferred: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    #[serde(default, alias = "stId")]
    pub id: String,
    #[serde(default, alias = "displayName")]
    pub name: String,
    #[serde(default, alias = "schemaClass")]
    pub schema_class: String,
}

// ---------------------------------------------------------------------------
// Implementation
// ---------------------------------------------------------------------------

impl ReactomeClient {
    pub fn new() -> Self {
        ReactomeClient {
            base: BaseClient::new(),
        }
    }

    pub fn with_client(base: BaseClient) -> Self {
        ReactomeClient { base }
    }

    /// Search Reactome by query string.
    pub fn search(&self, query: &str) -> Result<Vec<ReactomeEntry>> {
        let base = base_url();
        let url = format!(
            "{base}/search/query?query={}&cluster=true",
            crate::client::percent_encode(query)
        );
        let json = self
            .base
            .get_json_with_headers(&url, &[("Accept", "application/json")])?;
        Ok(parse_search_entries(&json))
    }

    /// Get a pathway by stable ID.
    pub fn pathway(&self, id: &str) -> Result<Pathway> {
        let base = base_url();
        let pw_url = format!("{base}/data/query/{id}");
        let json = self
            .base
            .get_json_with_headers(&pw_url, &[("Accept", "application/json")])?;
        require(&json, "Reactome", "a pathway", &["stId"])?;

        Ok(Pathway {
            id: json["stId"].as_str().unwrap_or(id).to_string(),
            name: json["displayName"].as_str().unwrap_or_default().to_string(),
            species: json["speciesName"].as_str().unwrap_or_default().to_string(),
            is_disease: json["isInDisease"].as_bool().unwrap_or(false),
            is_inferred: json["isInferred"].as_bool().unwrap_or(false),
        })
    }

    /// Find pathways associated with a gene (by gene name).
    pub fn pathways_for_gene(&self, gene: &str, species: &str) -> Result<Vec<Pathway>> {
        // Use the search endpoint filtered to pathways
        let url = gene_pathways_url(&base_url(), gene, species);
        let json = self
            .base
            .get_json_with_headers(&url, &[("Accept", "application/json")])?;
        Ok(parse_gene_pathways(&json))
    }

    /// Get events contained in a pathway.
    pub fn pathway_events(&self, id: &str) -> Result<Vec<Event>> {
        let base = base_url();
        let url = format!("{base}/data/pathway/{id}/containedEvents");
        let json = self
            .base
            .get_json_with_headers(&url, &[("Accept", "application/json")])?;

        let arr = json.as_array().ok_or_else(|| ApiError::Parse {
            context: "Reactome events".into(),
            source: "expected array".into(),
        })?;

        let mut events = Vec::new();
        for item in arr {
            events.push(Event {
                id: item["stId"].as_str().unwrap_or_default().to_string(),
                name: item["displayName"].as_str().unwrap_or_default().to_string(),
                schema_class: item["schemaClass"].as_str().unwrap_or_default().to_string(),
            });
        }
        Ok(events)
    }
}

impl Default for ReactomeClient {
    fn default() -> Self {
        Self::new()
    }
}

fn parse_search_entries(json: &serde_json::Value) -> Vec<ReactomeEntry> {
    let mut entries = Vec::new();
    if let Some(groups) = json["results"].as_array() {
        for group in groups {
            if let Some(items) = group["entries"].as_array() {
                for item in items {
                    entries.push(ReactomeEntry {
                        id: item["stId"].as_str().unwrap_or_default().to_string(),
                        name: strip_highlight(item["name"].as_str().unwrap_or_default()),
                        // Search entries name their class `type`; a group
                        // names the one its entries share `typeName`.
                        schema_class: item["schemaClass"]
                            .as_str()
                            .or_else(|| item["type"].as_str())
                            .or_else(|| group["typeName"].as_str())
                            .unwrap_or_default()
                            .to_string(),
                        species: item["species"]
                            .as_array()
                            .and_then(|a| a.first())
                            .and_then(|s| s.as_str())
                            .unwrap_or_default()
                            .to_string(),
                    });
                }
            }
        }
    }
    entries
}

/// How many pathways to ask for. The search returns 10 unless told
/// otherwise, and a well-studied gene is in several times that: TP53 is in 55.
const GENE_PATHWAY_ROWS: usize = 250;

fn gene_pathways_url(base: &str, gene: &str, species: &str) -> String {
    format!(
        "{base}/search/query?query={}&species={}&types=Pathway&cluster=true&rows={GENE_PATHWAY_ROWS}",
        crate::client::percent_encode(gene),
        crate::client::percent_encode(species)
    )
}

fn parse_gene_pathways(json: &serde_json::Value) -> Vec<Pathway> {
    let mut pathways = Vec::new();
    if let Some(groups) = json["results"].as_array() {
        for group in groups {
            if let Some(items) = group["entries"].as_array() {
                for item in items {
                    pathways.push(Pathway {
                        id: item["stId"].as_str().unwrap_or_default().to_string(),
                        name: strip_highlight(item["name"].as_str().unwrap_or_default()),
                        species: item["species"]
                            .as_array()
                            .and_then(|a| a.first())
                            .and_then(|s| s.as_str())
                            .unwrap_or_default()
                            .to_string(),
                        is_disease: item["isDisease"].as_bool().unwrap_or(false),
                        is_inferred: false,
                    });
                }
            }
        }
    }
    pathways
}

#[cfg(test)]
mod tests {
    use super::*;

    // `/search/query?query=TP53&species=Homo sapiens&types=Pathway&cluster=true`
    // as Reactome returns it, trimmed to two entries. Entries carry `type` and
    // `exactType`; there is no `schemaClass`, and a group is named by `typeName`.
    fn live_search_json() -> serde_json::Value {
        serde_json::from_str(
            r#"{"results":[{"entries":[
                {"dbId":"5633007","stId":"R-HSA-5633007","id":"R-HSA-5633007",
                 "name":"Regulation of <span class=\"highlighting\" >TP53</span> Activity",
                 "type":"Pathway","exactType":"Pathway","species":["Homo sapiens"],
                 "summation":"Protein stability and transcriptional activity of <span class=\"highlighting\" >TP53</span> (p53) tumor suppressor are regulated by post-translational modifications.",
                 "isDisease":false,"hasReferenceEntity":false,"hasEHLD":false},
                {"dbId":"204981","stId":"R-HSA-204981","id":"R-HSA-204981",
                 "name":"14-3-3epsilon attentuates NADE-related <span class=\"highlighting\" >apoptosis</span>",
                 "type":"Reaction","exactType":"binding","species":["Homo sapiens"],
                 "isDisease":false,"hasReferenceEntity":false}],
              "typeName":"Pathway","entriesCount":288,"rowCount":2}],
              "numberOfGroups":1,"numberOfMatches":288,"rowCount":2}"#,
        )
        .unwrap()
    }

    #[test]
    fn gene_pathway_names_are_free_of_search_highlighting() {
        let pathways = parse_gene_pathways(&live_search_json());
        assert_eq!(pathways[0].id, "R-HSA-5633007");
        assert_eq!(pathways[0].name, "Regulation of TP53 Activity");
        assert_eq!(pathways[0].species, "Homo sapiens");
    }

    #[test]
    fn search_entries_report_their_type() {
        let entries = parse_search_entries(&live_search_json());
        assert_eq!(entries[0].name, "Regulation of TP53 Activity");
        assert_eq!(entries[0].schema_class, "Pathway");
        assert_eq!(entries[1].schema_class, "Reaction");
    }

    // An entry without a type of its own takes its group's.
    #[test]
    fn search_entries_fall_back_to_the_group_type() {
        let mut json = live_search_json();
        json["results"][0]["entries"][0]
            .as_object_mut()
            .unwrap()
            .retain(|k, _| k != "type" && k != "exactType");
        let entries = parse_search_entries(&json);
        assert_eq!(entries[0].schema_class, "Pathway");
    }
}

#[cfg(test)]
mod audit_tests {
    use super::*;

    #[test]
    fn a_gene_search_asks_for_more_than_the_first_ten_pathways() {
        let url = gene_pathways_url(
            "https://reactome.org/ContentService",
            "TP53",
            "Homo sapiens",
        );
        assert!(url.contains("&rows=250"), "{url}");
        assert!(url.contains("types=Pathway"), "{url}");
    }
}

#[cfg(test)]
mod encoding_tests {
    use super::*;

    #[test]
    fn a_gene_or_species_cannot_add_its_own_parameters() {
        let url = gene_pathways_url("https://r", "TP53&rows=1", "Homo sapiens");
        assert!(
            url.contains("query=TP53%26rows%3D1&species=Homo%20sapiens&"),
            "{url}"
        );
    }
}
