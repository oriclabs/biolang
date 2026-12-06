//! Open Targets Platform API client.
//!
//! Uses the GraphQL endpoint at <https://api.platform.opentargets.org/api/v4/graphql>.

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::client::BaseClient;
use crate::config;
use crate::error::{ApiError, Result};

fn base_url() -> String {
    config::resolve_url(
        "opentargets",
        "https://api.platform.opentargets.org/api/v4/graphql",
    )
}

/// Open Targets Platform GraphQL client.
pub struct OpenTargetsClient {
    base: BaseClient,
}

// ---------------------------------------------------------------------------
// Response types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TargetInfo {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub approved_symbol: String,
    #[serde(default)]
    pub approved_name: String,
    #[serde(default)]
    pub biotype: String,
    #[serde(default)]
    pub chromosome: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DiseaseAssociation {
    #[serde(default)]
    pub disease_id: String,
    #[serde(default)]
    pub disease_name: String,
    #[serde(default)]
    pub score: f64,
    #[serde(default)]
    pub datatypes_score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DrugRecord {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub molecule_type: String,
    /// 0–4, derived from `max_clinical_stage` (approval counts as 4).
    #[serde(default)]
    pub max_clinical_trial_phase: i32,
    /// The stage as Open Targets reports it, e.g. "PHASE_2_3" or "APPROVAL".
    #[serde(default)]
    pub max_clinical_stage: String,
    #[serde(default)]
    pub indication: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SafetyEvent {
    #[serde(default)]
    pub event: String,
    #[serde(default)]
    pub effects: Vec<String>,
    #[serde(default)]
    pub sources: Vec<String>,
}

// ---------------------------------------------------------------------------
// Implementation
// ---------------------------------------------------------------------------

impl OpenTargetsClient {
    pub fn new() -> Self {
        OpenTargetsClient {
            base: BaseClient::new(),
        }
    }

    fn gql<T: for<'de> serde::Deserialize<'de>>(
        &self,
        query: &str,
        variables: serde_json::Value,
        path: &[&str],
    ) -> Result<T> {
        let url = base_url();
        let body = json!({ "query": query, "variables": variables });
        let resp = self.base.post_json(&url, &body)?;

        // Navigate the data path
        let mut cur = &resp;
        for key in path {
            cur = cur.get(key).ok_or_else(|| ApiError::Parse {
                context: "OpenTargets GraphQL".into(),
                source: format!("missing key '{key}' in response"),
            })?;
        }

        serde_json::from_value(cur.clone()).map_err(|e| ApiError::Parse {
            context: "OpenTargets GraphQL".into(),
            source: e.to_string(),
        })
    }

    /// Fetch basic target information by Ensembl gene ID.
    pub fn target(&self, gene_id: &str) -> Result<TargetInfo> {
        let query = r#"
            query Target($id: String!) {
                target(ensemblId: $id) {
                    id
                    approvedSymbol
                    approvedName
                    biotype
                    genomicLocation { chromosome }
                    functionDescriptions
                }
            }
        "#;
        let resp =
            self.gql::<serde_json::Value>(query, json!({ "id": gene_id }), &["data", "target"])?;
        if !is_a_target(&resp) {
            return Err(ApiError::Parse {
                context: "Open Targets target".into(),
                source: format!(
                    "no target has the ID '{gene_id}'; ot_target takes an Ensembl gene ID such as ENSG00000141510"
                ),
            });
        }

        Ok(TargetInfo {
            id: resp["id"].as_str().unwrap_or_default().to_string(),
            approved_symbol: resp["approvedSymbol"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            approved_name: resp["approvedName"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            biotype: resp["biotype"].as_str().unwrap_or_default().to_string(),
            chromosome: resp["genomicLocation"]["chromosome"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            description: resp["functionDescriptions"]
                .as_array()
                .and_then(|a| a.first())
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
        })
    }

    /// Fetch disease associations for a gene (sorted by overall score descending).
    pub fn disease_associations(
        &self,
        gene_id: &str,
        max: usize,
    ) -> Result<Vec<DiseaseAssociation>> {
        let resp = self.gql::<serde_json::Value>(
            ASSOCIATIONS_QUERY,
            json!({ "id": gene_id, "size": max }),
            &["data", "target", "associatedDiseases", "rows"],
        )?;
        parse_associations(&resp)
    }

    /// Fetch known drugs for a target.
    pub fn drugs(&self, gene_id: &str) -> Result<Vec<DrugRecord>> {
        let resp = self.gql::<serde_json::Value>(
            DRUGS_QUERY,
            json!({ "id": gene_id }),
            &["data", "target", "drugAndClinicalCandidates", "rows"],
        )?;
        parse_drugs(&resp)
    }

    /// Fetch safety events for a target.
    pub fn safety(&self, gene_id: &str) -> Result<Vec<SafetyEvent>> {
        let resp = self.gql::<serde_json::Value>(
            SAFETY_QUERY,
            json!({ "id": gene_id }),
            &["data", "target", "safetyLiabilities"],
        )?;
        parse_safety(&resp)
    }
}

// ---------------------------------------------------------------------------
// Queries and parsers
// ---------------------------------------------------------------------------

const ASSOCIATIONS_QUERY: &str = r#"
    query Associations($id: String!, $size: Int!) {
        target(ensemblId: $id) {
            associatedDiseases(orderByScore: "score", page: { size: $size, index: 0 }) {
                rows {
                    disease { id name }
                    score
                    datatypeScores { id score }
                }
            }
        }
    }
"#;

const DRUGS_QUERY: &str = r#"
    query Drugs($id: String!) {
        target(ensemblId: $id) {
            drugAndClinicalCandidates {
                rows {
                    maxClinicalStage
                    drug { id name drugType }
                    diseases { diseaseFromSource disease { name } }
                }
            }
        }
    }
"#;

const SAFETY_QUERY: &str = r#"
    query Safety($id: String!) {
        target(ensemblId: $id) {
            safetyLiabilities {
                event
                effects { direction dosing }
                datasource
            }
        }
    }
"#;

fn parse_associations(rows: &serde_json::Value) -> Result<Vec<DiseaseAssociation>> {
    let rows = rows.as_array().ok_or_else(|| ApiError::Parse {
        context: "OpenTargets associations".into(),
        source: "expected array".into(),
    })?;

    let mut out = Vec::new();
    for row in rows {
        out.push(DiseaseAssociation {
            disease_id: row["disease"]["id"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            disease_name: row["disease"]["name"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            score: row["score"].as_f64().unwrap_or(0.0),
            datatypes_score: row["datatypeScores"]
                .as_array()
                .and_then(|a| a.first())
                .and_then(|v| v["score"].as_f64())
                .unwrap_or(0.0),
        });
    }
    Ok(out)
}

/// Whether the API returned a target. For an ID it does not know it answers
/// `null` without an error, which used to come back as a record of empty strings.
fn is_a_target(target: &serde_json::Value) -> bool {
    target["id"].as_str().is_some_and(|id| !id.is_empty())
}

fn parse_drugs(rows: &serde_json::Value) -> Result<Vec<DrugRecord>> {
    let rows = rows.as_array().ok_or_else(|| ApiError::Parse {
        context: "OpenTargets drugs".into(),
        source: "expected array".into(),
    })?;

    let mut out = Vec::new();
    for row in rows {
        let stage = row["maxClinicalStage"].as_str().unwrap_or_default();

        // A row is one drug with every disease it was tried in. The same
        // disease is often listed under several source spellings.
        let mut indications: Vec<String> = Vec::new();
        for d in row["diseases"].as_array().into_iter().flatten() {
            let name = d["disease"]["name"]
                .as_str()
                .or_else(|| d["diseaseFromSource"].as_str())
                .unwrap_or_default();
            if !name.is_empty() && !indications.iter().any(|i| i == name) {
                indications.push(name.to_string());
            }
        }
        if indications.is_empty() {
            indications.push(String::new());
        }

        for indication in indications {
            out.push(DrugRecord {
                id: row["drug"]["id"].as_str().unwrap_or_default().to_string(),
                name: row["drug"]["name"].as_str().unwrap_or_default().to_string(),
                molecule_type: row["drug"]["drugType"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                max_clinical_trial_phase: stage_to_phase(stage),
                max_clinical_stage: stage.to_string(),
                indication,
            });
        }
    }
    Ok(out)
}

/// The numeric phase the API used to report, from the stage name it reports
/// now. A combined stage counts as its later phase; stages that are not a
/// phase at all ("WITHDRAWAL", "UNKNOWN") are 0.
fn stage_to_phase(stage: &str) -> i32 {
    match stage {
        "APPROVAL" | "PHASE_4" => 4,
        "PHASE_3" | "PHASE_2_3" => 3,
        "PHASE_2" | "PHASE_1_2" => 2,
        "PHASE_1" => 1,
        _ => 0,
    }
}

fn parse_safety(items: &serde_json::Value) -> Result<Vec<SafetyEvent>> {
    let arr = items.as_array().ok_or_else(|| ApiError::Parse {
        context: "OpenTargets safety".into(),
        source: "expected array".into(),
    })?;

    let mut out = Vec::new();
    for item in arr {
        let effects = item["effects"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|e| {
                        let direction = e["direction"].as_str().unwrap_or("");
                        match e["dosing"].as_str() {
                            Some(dosing) if !dosing.is_empty() => {
                                format!("{direction} ({dosing})")
                            }
                            _ => direction.to_string(),
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();

        let sources = item["datasource"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(|s| vec![s.to_string()])
            .unwrap_or_default();

        out.push(SafetyEvent {
            event: item["event"].as_str().unwrap_or_default().to_string(),
            effects,
            sources,
        });
    }
    Ok(out)
}

impl Default for OpenTargetsClient {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_target_info() {
        let json: serde_json::Value = serde_json::from_str(
            r#"{
            "id": "ENSG00000157764",
            "approvedSymbol": "BRAF",
            "approvedName": "B-Raf proto-oncogene",
            "biotype": "protein_coding",
            "genomicLocation": { "chromosome": "7" },
            "functionDescriptions": ["Protein kinase involved in MAPK signaling"]
        }"#,
        )
        .unwrap();

        let info = TargetInfo {
            id: json["id"].as_str().unwrap_or_default().to_string(),
            approved_symbol: json["approvedSymbol"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            approved_name: json["approvedName"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            biotype: json["biotype"].as_str().unwrap_or_default().to_string(),
            chromosome: json["genomicLocation"]["chromosome"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            description: json["functionDescriptions"]
                .as_array()
                .and_then(|a| a.first())
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
        };

        assert_eq!(info.id, "ENSG00000157764");
        assert_eq!(info.approved_symbol, "BRAF");
        assert_eq!(info.biotype, "protein_coding");
        assert_eq!(info.chromosome, "7");
        assert_eq!(
            info.description,
            "Protein kinase involved in MAPK signaling"
        );
    }

    #[test]
    fn test_parse_disease_associations() {
        // Rows for ENSG00000141510 as the live API returns them.
        let json: serde_json::Value = serde_json::from_str(
            r#"[
            {
                "disease": { "id": "MONDO_0018875", "name": "Li-Fraumeni syndrome" },
                "score": 0.8763240905984302,
                "datatypeScores": [
                    { "id": "genetic_literature", "score": 0.8539007869518103 },
                    { "id": "literature", "score": 0.372399684507101 }
                ]
            },
            {
                "disease": { "id": "MONDO_0007256", "name": "hepatocellular carcinoma" },
                "score": 0.7969946589966099,
                "datatypeScores": []
            }
        ]"#,
        )
        .unwrap();

        let rows = parse_associations(&json).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].disease_id, "MONDO_0018875");
        assert_eq!(rows[0].disease_name, "Li-Fraumeni syndrome");
        assert!((rows[0].score - 0.8763240905984302).abs() < 1e-12);
        assert!((rows[0].datatypes_score - 0.8539007869518103).abs() < 1e-12);
        assert_eq!(rows[1].datatypes_score, 0.0);
    }

    // Each of these asked for a field the schema no longer has, and one unknown
    // field fails the whole GraphQL request with HTTP 400.
    #[test]
    fn queries_use_only_fields_the_current_schema_has() {
        assert!(!ASSOCIATIONS_QUERY.contains("componentId"));
        assert!(ASSOCIATIONS_QUERY.contains("datatypeScores { id score }"));

        assert!(!DRUGS_QUERY.contains("knownDrugs"));
        assert!(!DRUGS_QUERY.contains("maxPhase"));
        assert!(DRUGS_QUERY.contains("drugAndClinicalCandidates"));

        // `datasource` is a plain string now, so it takes no sub-selection.
        assert!(!SAFETY_QUERY.contains("datasource {"));
        assert!(SAFETY_QUERY.contains("datasource"));
    }

    #[test]
    fn test_parse_drug_record() {
        // `drugAndClinicalCandidates.rows` in the shape the live API returns
        // for ENSG00000146648: one row per drug, each with its own list of
        // diseases. The first two rows are real (the second's stage changed
        // to cover approval); the third is made up to cover an empty list.
        let json: serde_json::Value = serde_json::from_str(
            r#"[
            {
                "maxClinicalStage": "PHASE_3",
                "drug": { "id": "CHEMBL3678958", "name": "RUSERONTINIB", "drugType": "Small molecule" },
                "diseases": [
                    { "diseaseFromSource": "acute myeloid leukemia", "disease": { "name": "acute myeloid leukemia" } },
                    { "diseaseFromSource": "solid tumor", "disease": null },
                    { "diseaseFromSource": "neoplasm", "disease": { "name": "neoplasm" } }
                ]
            },
            {
                "maxClinicalStage": "APPROVAL",
                "drug": { "id": "CHEMBL3544983", "name": "TESEVATINIB", "drugType": "Small molecule" },
                "diseases": [
                    { "diseaseFromSource": "non-small cell lung cancer", "disease": { "name": "non-small cell lung carcinoma" } },
                    { "diseaseFromSource": "non-small-cell lung cancer", "disease": { "name": "non-small cell lung carcinoma" } }
                ]
            },
            {
                "maxClinicalStage": "PHASE_1_2",
                "drug": { "id": "CHEMBL0000001", "name": "NO-DISEASE-LISTED", "drugType": "Antibody" },
                "diseases": []
            }
        ]"#,
        )
        .unwrap();

        let recs = parse_drugs(&json).unwrap();
        // One record per drug and indication, as `knownDrugs` used to give.
        let pairs: Vec<(&str, &str)> = recs
            .iter()
            .map(|r| (r.name.as_str(), r.indication.as_str()))
            .collect();
        assert_eq!(
            pairs,
            vec![
                ("RUSERONTINIB", "acute myeloid leukemia"),
                ("RUSERONTINIB", "solid tumor"),
                ("RUSERONTINIB", "neoplasm"),
                ("TESEVATINIB", "non-small cell lung carcinoma"),
                ("NO-DISEASE-LISTED", ""),
            ]
        );
        assert_eq!(recs[0].id, "CHEMBL3678958");
        assert_eq!(recs[0].molecule_type, "Small molecule");
        assert_eq!(recs[0].max_clinical_stage, "PHASE_3");
        assert_eq!(recs[0].max_clinical_trial_phase, 3);
        assert_eq!(recs[3].max_clinical_stage, "APPROVAL");
        assert_eq!(recs[3].max_clinical_trial_phase, 4);
        assert_eq!(recs[4].max_clinical_trial_phase, 2);
    }

    #[test]
    fn test_parse_safety_event() {
        // `safetyLiabilities` for ENSG00000146648 as the live API returns them,
        // plus one effect that names a dosing.
        let json: serde_json::Value = serde_json::from_str(
            r#"[
            {
                "event": "ALT increase",
                "effects": [{ "direction": "Inhibition/Decrease/Downregulation", "dosing": null }],
                "datasource": "Brennan et al. (2024)"
            },
            { "event": "Diarrhea", "effects": [], "datasource": "ClinPGx" },
            {
                "event": "cardiotoxicity",
                "effects": [{ "direction": "activation", "dosing": "high" }],
                "datasource": "FDA"
            }
        ]"#,
        )
        .unwrap();

        let events = parse_safety(&json).unwrap();
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].event, "ALT increase");
        assert_eq!(events[0].sources, vec!["Brennan et al. (2024)"]);
        // No dosing: just the direction, not "direction ()".
        assert_eq!(
            events[0].effects,
            vec!["Inhibition/Decrease/Downregulation"]
        );
        assert!(events[1].effects.is_empty());
        assert_eq!(events[1].sources, vec!["ClinPGx"]);
        assert_eq!(events[2].effects, vec!["activation (high)"]);
    }

    #[test]
    fn test_default_client_constructs() {
        let client = OpenTargetsClient::default();
        // Just ensure it constructs without panicking
        let _ = client;
    }
}

#[cfg(test)]
mod audit_tests {
    use super::*;

    #[test]
    fn an_unknown_id_is_not_a_target() {
        assert!(!is_a_target(&serde_json::Value::Null));
        assert!(!is_a_target(&json!({ "id": "" })));
        assert!(is_a_target(
            &json!({ "id": "ENSG00000141510", "approvedSymbol": "TP53" })
        ));
    }
}
