//! RCSB PDB (Protein Data Bank) API client.
//!
//! Structure entries, entities, sequence annotations.
//! API docs: <https://data.rcsb.org/redoc/index.html>

use serde::{Deserialize, Serialize};

use crate::client::{require, BaseClient};
use crate::config;
use crate::error::{ApiError, Result};

fn data_base_url() -> String {
    config::resolve_url("pdb_data", "https://data.rcsb.org/rest/v1/core")
}

fn search_base_url() -> String {
    config::resolve_url("pdb_search", "https://search.rcsb.org/rcsbsearch/v2/query")
}

/// RCSB PDB API client.
pub struct PdbClient {
    base: BaseClient,
}

// ---------------------------------------------------------------------------
// Response types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdbEntry {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub method: String,
    #[serde(default)]
    pub resolution: Option<f64>,
    #[serde(default)]
    pub release_date: String,
    #[serde(default)]
    pub organism: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdbEntity {
    pub entity_id: u32,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub entity_type: String,
    /// "Protein", "DNA", "RNA" or "NA-hybrid", as RCSB classifies the polymer.
    #[serde(default)]
    pub polymer_type: String,
    /// The chains that are copies of this entity, by author chain ID.
    #[serde(default)]
    pub chains: Vec<String>,
    #[serde(default)]
    pub sequence: String,
}

// ---------------------------------------------------------------------------
// Implementation
// ---------------------------------------------------------------------------

impl PdbClient {
    pub fn new() -> Self {
        PdbClient {
            base: BaseClient::new(),
        }
    }

    pub fn with_client(base: BaseClient) -> Self {
        PdbClient { base }
    }

    /// Get a PDB entry by ID (e.g. "4HHB").
    pub fn entry(&self, pdb_id: &str) -> Result<PdbEntry> {
        let data_base = data_base_url();
        let id = pdb_id.to_uppercase();
        let url = format!("{data_base}/entry/{id}");
        let json = self.base.get_json(&url)?;

        // The entry record carries no organism; its polymer entities do. An
        // entry without one (or a failed lookup) just has no organism to show.
        let organism = first_entity_organism(&json, |entity_id| {
            let url = format!("{data_base}/polymer_entity/{id}/{entity_id}");
            self.base.get_json(&url).ok()
        });

        Ok(PdbEntry {
            id: id.clone(),
            title: json["struct"]["title"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            method: json["exptl"]
                .as_array()
                .and_then(|a| a.first())
                .and_then(|e| e["method"].as_str())
                .unwrap_or_default()
                .to_string(),
            resolution: json["rcsb_entry_info"]["resolution_combined"]
                .as_array()
                .and_then(|a| a.first())
                .and_then(|v| v.as_f64()),
            release_date: json["rcsb_accession_info"]["initial_release_date"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            organism,
        })
    }

    /// Get a specific entity within a PDB entry.
    pub fn entity(&self, pdb_id: &str, entity_id: u32) -> Result<PdbEntity> {
        let data_base = data_base_url();
        let id = pdb_id.to_uppercase();
        let url = format!("{data_base}/polymer_entity/{id}/{entity_id}");
        let json = self.base.get_json(&url)?;

        Ok(parse_entity(&json, entity_id))
    }

    /// The polymer entities of an entry, in the entry's own numbering.
    pub fn polymer_entity_ids(&self, pdb_id: &str) -> Result<Vec<u32>> {
        let data_base = data_base_url();
        let id = pdb_id.to_uppercase();
        let json = self.base.get_json(&format!("{data_base}/entry/{id}"))?;
        Ok(polymer_entity_ids_of(&json))
    }

    /// Full-text search, returns PDB IDs.
    pub fn search(&self, query: &str) -> Result<Vec<String>> {
        let body = serde_json::json!({
            "query": {
                "type": "terminal",
                "service": "full_text",
                "parameters": {
                    "value": query
                }
            },
            "return_type": "entry",
            "request_options": {
                "results_content_type": ["experimental"],
                "paginate": {
                    "start": 0,
                    "rows": 25
                }
            }
        });
        let search_base = search_base_url();
        // RCSB answers a search with no hits with 204 and no body.
        let json = self.base.post_json_allow_empty(&search_base, &body)?;
        if json.is_null() {
            return Ok(Vec::new());
        }
        require(&json, "RCSB PDB", "search results", &["result_set"])?;

        let ids: Vec<String> = json["result_set"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|r| r["identifier"].as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        Ok(ids)
    }

    /// Get sequence for a specific entity.
    pub fn sequence(&self, pdb_id: &str, entity_id: u32) -> Result<String> {
        let ent = self.entity(pdb_id, entity_id)?;
        if ent.sequence.is_empty() {
            Err(ApiError::Parse {
                context: format!("PDB {pdb_id} entity {entity_id}"),
                source: "no sequence available".into(),
            })
        } else {
            Ok(ent.sequence)
        }
    }
}

impl Default for PdbClient {
    fn default() -> Self {
        Self::new()
    }
}

fn parse_entity(json: &serde_json::Value, entity_id: u32) -> PdbEntity {
    let text = |value: &serde_json::Value| value.as_str().unwrap_or_default().to_string();
    PdbEntity {
        entity_id,
        description: text(&json["rcsb_polymer_entity"]["pdbx_description"]),
        entity_type: text(&json["entity_poly"]["type"]),
        polymer_type: text(&json["entity_poly"]["rcsb_entity_polymer_type"]),
        chains: json["rcsb_polymer_entity_container_identifiers"]["auth_asym_ids"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|chain| chain.as_str().map(String::from))
            .collect(),
        sequence: text(&json["entity_poly"]["pdbx_seq_one_letter_code_can"]),
    }
}

/// Every polymer entity ID in an `/entry/{id}` response.
fn polymer_entity_ids_of(entry: &serde_json::Value) -> Vec<u32> {
    entry["rcsb_entry_container_identifiers"]["polymer_entity_ids"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|id| id.as_str().and_then(|id| id.parse().ok()))
        .collect()
}

/// The first polymer entity of an entry, from the `/entry/{id}` response.
/// The source organism of the first polymer entity that has one, fetching
/// each entity in turn with `fetch`. Only the first was read, so an entry
/// that starts with synthetic DNA, as 1TUP does before its p53, had none.
fn first_entity_organism(
    entry: &serde_json::Value,
    mut fetch: impl FnMut(&str) -> Option<serde_json::Value>,
) -> String {
    entry["rcsb_entry_container_identifiers"]["polymer_entity_ids"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|id| id.as_str())
        .find_map(|id| {
            let organism = entity_organism(&fetch(id)?);
            (!organism.is_empty()).then_some(organism)
        })
        .unwrap_or_default()
}

/// Source organism of a polymer entity, from the `/polymer_entity/{id}/{n}` response.
fn entity_organism(entity: &serde_json::Value) -> String {
    let source = &entity["rcsb_entity_source_organism"][0];
    source["scientific_name"]
        .as_str()
        .or_else(|| source["ncbi_scientific_name"].as_str())
        .unwrap_or_default()
        .to_string()
}

#[cfg(test)]
mod organism_tests {
    use super::*;

    fn entity(json: &str) -> serde_json::Value {
        serde_json::from_str(json).unwrap()
    }

    // 1TUP: two synthetic DNA strands, then p53. The first entity has no
    // source organism, so the organism was "".
    #[test]
    fn the_organism_is_the_first_one_an_entity_has() {
        let entry = entity(
            r#"{"rcsb_entry_container_identifiers":{"polymer_entity_ids":["1","2","3"]}}"#,
        );
        let mut asked = Vec::new();
        let organism = first_entity_organism(&entry, |id| {
            asked.push(id.to_string());
            Some(match id {
                "3" => entity(
                    r#"{"rcsb_entity_source_organism":[{"scientific_name":"Homo sapiens"}],
                        "rcsb_entity_host_organism":[{"scientific_name":"Escherichia coli"}]}"#,
                ),
                _ => entity(r#"{"entity_poly":{"rcsb_entity_polymer_type":"DNA"}}"#),
            })
        });
        assert_eq!(organism, "Homo sapiens");
        assert_eq!(asked, ["1", "2", "3"]);
    }

    // The walk stops at the first organism, and an entry with none has none.
    #[test]
    fn the_walk_stops_at_the_first_organism() {
        let entry = entity(
            r#"{"rcsb_entry_container_identifiers":{"polymer_entity_ids":["1","2"]}}"#,
        );
        let mut asked = 0;
        let organism = first_entity_organism(&entry, |_| {
            asked += 1;
            Some(entity(
                r#"{"rcsb_entity_source_organism":[{"scientific_name":"Severe acute respiratory syndrome coronavirus 2"}]}"#,
            ))
        });
        assert_eq!(organism, "Severe acute respiratory syndrome coronavirus 2");
        assert_eq!(asked, 1);
        assert_eq!(first_entity_organism(&entry, |_| None), "");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The entry record names its entities but says nothing about organisms;
    // those live on each polymer entity. Both fixtures are 6LU7, trimmed.
    #[test]
    fn the_organism_is_looked_for_in_the_entry_s_polymer_entities() {
        let entry: serde_json::Value = serde_json::from_str(
            r#"{"rcsb_id":"6LU7",
                "rcsb_entry_container_identifiers":{"assembly_ids":["1"],"entity_ids":["1","2","3"],
                  "entry_id":"6LU7","model_ids":[1],"polymer_entity_ids":["1","2"],"pubmed_id":32272481,"rcsb_id":"6LU7"},
                "rcsb_entry_info":{"polymer_entity_count_protein":2,"resolution_combined":[2.16]},
                "exptl":[{"crystals_number":1,"method":"X-RAY DIFFRACTION"}],
                "struct":{"pdbx_CASP_flag":"N","title":"The crystal structure of COVID-19 main protease in complex with an inhibitor N3"},
                "rcsb_accession_info":{"initial_release_date":"2020-02-05T00:00:00.000+00:00"}}"#,
        )
        .unwrap();
        let mut asked = Vec::new();
        let organism = first_entity_organism(&entry, |id| {
            asked.push(id.to_string());
            serde_json::from_str(
                r#"{"rcsb_entity_source_organism":[{"scientific_name":"Severe acute respiratory syndrome coronavirus 2"}]}"#,
            )
            .ok()
        });
        assert_eq!(asked, ["1"]);
        assert_eq!(organism, "Severe acute respiratory syndrome coronavirus 2");
        assert_eq!(first_entity_organism(&serde_json::json!({}), |_| None), "");
    }

    #[test]
    fn organism_is_read_from_the_polymer_entity() {
        let entity: serde_json::Value = serde_json::from_str(
            r#"{"rcsb_entity_source_organism":[{"scientific_name":"Severe acute respiratory syndrome coronavirus 2",
                  "ncbi_scientific_name":"Severe acute respiratory syndrome coronavirus 2","source_type":"genetically engineered"}],
                "rcsb_polymer_entity":{"pdbx_description":"3C-like proteinase"},
                "entity_poly":{"type":"polypeptide(L)","pdbx_seq_one_letter_code_can":"SGFRKMAFPSGKVEGCMVQV"}}"#,
        )
        .unwrap();
        assert_eq!(
            entity_organism(&entity),
            "Severe acute respiratory syndrome coronavirus 2"
        );
        // A synthetic peptide has no source organism.
        assert_eq!(entity_organism(&serde_json::json!({})), "");
    }
}

#[cfg(test)]
mod audit_tests {
    use super::*;

    // 1TUP: entity 1 is a DNA strand, and the entry has three polymer entities.
    #[test]
    fn an_entity_knows_its_polymer_type_and_chains() {
        let live = serde_json::json!({
            "rcsb_polymer_entity": { "pdbx_description": "DNA (5'-D(*TP*TP*TP*CP*CP*TP*AP*GP*AP*CP*TP*TP*GP*CP*CP*CP*AP*AP*TP*TP*A)-3')" },
            "entity_poly": {
                "type": "polydeoxyribonucleotide",
                "rcsb_entity_polymer_type": "DNA",
                "pdbx_seq_one_letter_code_can": "TTTCCTAGACTTGCCCAATTA"
            },
            "rcsb_polymer_entity_container_identifiers": { "auth_asym_ids": ["E"] }
        });
        let entity = parse_entity(&live, 1);
        assert_eq!(entity.polymer_type, "DNA");
        assert_eq!(entity.chains, vec!["E"]);
        assert_eq!(entity.sequence, "TTTCCTAGACTTGCCCAATTA");
    }

    #[test]
    fn every_polymer_entity_of_an_entry_is_listed() {
        let entry = serde_json::json!({
            "rcsb_entry_container_identifiers": { "polymer_entity_ids": ["1", "2", "3"] }
        });
        assert_eq!(polymer_entity_ids_of(&entry), vec![1, 2, 3]);
        assert!(polymer_entity_ids_of(&serde_json::json!({})).is_empty());
    }
}
