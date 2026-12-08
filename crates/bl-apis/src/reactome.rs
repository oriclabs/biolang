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
    ///
    /// The lowest-level pathways Reactome maps the gene to, by symbol, UniProt
    /// accession or Ensembl gene ID. It ran a text search, which gave the
    /// pathways whose text mentions the name: for MYC, "Infection with
    /// Mycobacterium tuberculosis" first. A gene Reactome has no pathways for
    /// gives an empty list; a species it does not have is an error.
    pub fn pathways_for_gene(&self, gene: &str, species: &str) -> Result<Vec<Pathway>> {
        let base = base_url();
        let url = gene_pathways_url(&base, gene, species);
        match self
            .base
            .get_json_with_headers(&url, &[("Accept", "application/json")])
        {
            Ok(json) => Ok(parse_gene_pathways(&json)),
            // Reactome says 404 for a gene with no pathways and for a species
            // it does not have alike.
            Err(ApiError::Http { status: 404, .. }) => {
                let all = self.base.get_json_with_headers(
                    &format!("{base}/data/species/all"),
                    &[("Accept", "application/json")],
                )?;
                if species_listed(&all, species) {
                    Ok(Vec::new())
                } else {
                    Err(ApiError::Format {
                        service: "Reactome".into(),
                        what: "pathways".into(),
                        missing: Vec::new(),
                        said: Some(format!(
                            "it has no species '{species}'; give a species name such as \"Homo sapiens\" or a taxon ID such as 9606"
                        )),
                    })
                }
            }
            Err(error) => Err(error),
        }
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
/// The mapping service's address for a gene's pathways: an Ensembl gene ID
/// through Ensembl, anything else (a symbol or a UniProt accession) through
/// UniProt, which takes both.
fn gene_pathways_url(base: &str, gene: &str, species: &str) -> String {
    let resource = if gene.starts_with("ENS") && gene.contains('G') {
        "ENSEMBL"
    } else {
        "UniProt"
    };
    format!(
        "{base}/data/mapping/{resource}/{}/pathways?species={}",
        crate::client::percent_encode(gene),
        crate::client::percent_encode(species)
    )
}

fn parse_gene_pathways(json: &serde_json::Value) -> Vec<Pathway> {
    json.as_array()
        .into_iter()
        .flatten()
        .map(|item| Pathway {
            id: item["stId"].as_str().unwrap_or_default().to_string(),
            name: item["displayName"].as_str().unwrap_or_default().to_string(),
            species: item["speciesName"].as_str().unwrap_or_default().to_string(),
            is_disease: item["isInDisease"].as_bool().unwrap_or(false),
            is_inferred: item["isInferred"].as_bool().unwrap_or(false),
        })
        .collect()
}

/// Whether Reactome's species list (`/data/species/all`) has `species`, by
/// name, in any case, or by taxon ID.
fn species_listed(all: &serde_json::Value, species: &str) -> bool {
    all.as_array().into_iter().flatten().any(|s| {
        s["displayName"]
            .as_str()
            .is_some_and(|name| name.eq_ignore_ascii_case(species.trim()))
            || s["taxId"].as_str() == Some(species.trim())
    })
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
mod gene_pathway_tests {
    use super::*;

    // A gene's pathways are the ones Reactome maps it to. A text search for
    // "MYC" gave pathways whose text mentions it, the first of them
    // "Infection with Mycobacterium tuberculosis".
    #[test]
    fn a_gene_is_looked_up_in_the_mapping_service() {
        assert_eq!(
            gene_pathways_url("https://r", "MYC", "Homo sapiens"),
            "https://r/data/mapping/UniProt/MYC/pathways?species=Homo%20sapiens"
        );
        assert_eq!(
            gene_pathways_url("https://r", "P01106", "9606"),
            "https://r/data/mapping/UniProt/P01106/pathways?species=9606"
        );
        // An Ensembl gene is mapped through Ensembl.
        assert_eq!(
            gene_pathways_url("https://r", "ENSG00000141510", "Homo sapiens"),
            "https://r/data/mapping/ENSEMBL/ENSG00000141510/pathways?species=Homo%20sapiens"
        );
    }

    #[test]
    fn a_gene_or_species_cannot_add_its_own_parameters() {
        let url = gene_pathways_url("https://r", "TP53/x?a=1", "Homo sapiens&b=2");
        assert_eq!(
            url,
            "https://r/data/mapping/UniProt/TP53%2Fx%3Fa%3D1/pathways?species=Homo%20sapiens%26b%3D2"
        );
    }

    // `/data/mapping/UniProt/MYC/pathways?species=Homo sapiens`, trimmed.
    #[test]
    fn mapped_pathways_are_read_with_their_species() {
        let json: serde_json::Value = serde_json::from_str(
            r#"[{"dbId":1362277,"displayName":"Transcription of E2F targets under negative control by DREAM complex",
                 "stId":"R-HSA-1362277","isInDisease":false,"isInferred":false,"speciesName":"Homo sapiens",
                 "schemaClass":"Pathway","className":"Pathway"},
                {"dbId":2644606,"displayName":"Constitutive Signaling by NOTCH1 PEST Domain Mutants",
                 "stId":"R-HSA-2644606","isInDisease":true,"isInferred":false,"speciesName":"Homo sapiens",
                 "schemaClass":"Pathway","className":"Pathway"}]"#,
        )
        .unwrap();
        let pathways = parse_gene_pathways(&json);
        assert_eq!(pathways.len(), 2);
        assert_eq!(pathways[0].id, "R-HSA-1362277");
        assert_eq!(
            pathways[0].name,
            "Transcription of E2F targets under negative control by DREAM complex"
        );
        assert_eq!(pathways[0].species, "Homo sapiens");
        assert!(!pathways[0].is_disease && pathways[1].is_disease);
    }

    // Reactome answers 404 both for a gene with no pathways and for a species
    // it does not have; the species list tells them apart.
    #[test]
    fn a_species_is_known_by_name_or_taxon() {
        let species: serde_json::Value = serde_json::from_str(
            r#"[{"displayName":"Homo sapiens","taxId":"9606"},
                {"displayName":"Mus musculus","taxId":"10090"}]"#,
        )
        .unwrap();
        assert!(species_listed(&species, "Homo sapiens"));
        assert!(species_listed(&species, "homo sapiens"));
        assert!(species_listed(&species, "10090"));
        assert!(!species_listed(&species, "Homo sapien"));
    }
}
