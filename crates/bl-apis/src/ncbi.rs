//! NCBI E-utilities client.
//!
//! Covers databases: gene, pubmed, nucleotide, protein, snp, clinvar, taxonomy, etc.
//! API docs: <https://www.ncbi.nlm.nih.gov/books/NBK25497/>

use serde::{Deserialize, Serialize};

use crate::client::{require, BaseClient};
use crate::config;
use crate::error::Result;

fn base_url() -> String {
    config::resolve_url("ncbi", "https://eutils.ncbi.nlm.nih.gov/entrez/eutils")
}

/// NCBI E-utilities client.
pub struct NcbiClient {
    base: BaseClient,
}

// ---------------------------------------------------------------------------
// Response types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    pub ids: Vec<String>,
    pub count: u64,
    #[serde(default)]
    pub webenv: Option<String>,
    #[serde(default)]
    pub query_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneSummary {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub symbol: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub organism: String,
    #[serde(default)]
    pub chromosome: String,
    #[serde(default)]
    pub location: String,
    #[serde(default)]
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocSummary {
    pub uid: String,
    #[serde(flatten)]
    pub fields: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DbInfo {
    pub db_name: String,
    #[serde(default)]
    pub count: u64,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinkResult {
    pub links: Vec<LinkSet>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinkSet {
    pub dbto: String,
    pub ids: Vec<String>,
}

// ---------------------------------------------------------------------------
// Implementation
// ---------------------------------------------------------------------------

impl NcbiClient {
    pub fn new() -> Self {
        NcbiClient {
            base: BaseClient::new(),
        }
    }

    pub fn with_client(base: BaseClient) -> Self {
        NcbiClient { base }
    }

    fn api_key_param(&self) -> String {
        match self.base.get_api_key("NCBI_API_KEY") {
            Some(k) => format!("&api_key={k}"),
            None => String::new(),
        }
    }

    // -- Core E-utilities --

    /// Search an NCBI database. Returns matching IDs.
    pub fn esearch(&self, db: &str, term: &str, max: usize) -> Result<SearchResult> {
        let base = base_url();
        let encoded_term = urlencod(term);
        let url = format!(
            "{base}/esearch.fcgi?db={db}&term={encoded_term}&retmax={max}&retmode=json&usehistory=y{}",
            self.api_key_param()
        );
        let json = self.base.get_json(&url)?;
        parse_esearch(&json)
    }

    /// Fetch document summaries by IDs.
    pub fn esummary(&self, db: &str, ids: &[&str]) -> Result<Vec<DocSummary>> {
        let base = base_url();
        let id_str = ids.join(",");
        let url = format!(
            "{base}/esummary.fcgi?db={db}&id={id_str}&retmode=json{}",
            self.api_key_param()
        );
        let json = self.base.get_json(&url)?;
        require(&json, "NCBI", "summaries", &["result"])?;

        let result = &json["result"];
        let uids: Vec<String> = result["uids"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();

        let mut summaries = Vec::new();
        for uid in &uids {
            if let Some(obj) = result[uid].as_object() {
                summaries.push(DocSummary {
                    uid: uid.clone(),
                    fields: obj.clone(),
                });
            }
        }
        Ok(summaries)
    }

    /// Fetch records as text (specify rettype: "fasta", "gb", "xml", etc.).
    pub fn efetch_text(&self, db: &str, ids: &[&str], rettype: &str) -> Result<String> {
        let base = base_url();
        let id_str = ids.join(",");
        let url = format!(
            "{base}/efetch.fcgi?db={db}&id={id_str}&rettype={rettype}&retmode=text{}",
            self.api_key_param()
        );
        if rettype.starts_with("fasta") {
            // An error line where a sequence belongs must not become data.
            return self.base.get_fasta(&url);
        }
        self.base.get_text(&url)
    }

    /// Fetch records in FASTA format.
    pub fn efetch_fasta(&self, db: &str, ids: &[&str]) -> Result<String> {
        self.efetch_text(db, ids, "fasta")
    }

    /// Get database information.
    pub fn einfo(&self, db: &str) -> Result<DbInfo> {
        let base = base_url();
        let url = format!(
            "{base}/einfo.fcgi?db={db}&retmode=json{}",
            self.api_key_param()
        );
        let json = self.base.get_json(&url)?;
        parse_einfo(&json, db)
    }

    /// Link records across databases.
    pub fn elink(&self, dbfrom: &str, dbto: &str, ids: &[&str]) -> Result<LinkResult> {
        let base = base_url();
        let id_str = ids.join(",");
        let url = format!(
            "{base}/elink.fcgi?dbfrom={dbfrom}&db={dbto}&id={id_str}&retmode=json{}",
            self.api_key_param()
        );
        let json = self.base.get_json(&url)?;
        require(&json, "NCBI", "links", &["linksets"])?;

        let mut link_sets = Vec::new();
        if let Some(sets) = json["linksets"].as_array() {
            for set in sets {
                if let Some(dbs) = set["linksetdbs"].as_array() {
                    for db_entry in dbs {
                        let dbto_name = db_entry["dbto"].as_str().unwrap_or_default().to_string();
                        let link_ids: Vec<String> = db_entry["links"]
                            .as_array()
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|v| v["id"].as_str().map(String::from))
                                    .collect()
                            })
                            .unwrap_or_default();
                        link_sets.push(LinkSet {
                            dbto: dbto_name,
                            ids: link_ids,
                        });
                    }
                }
            }
        }
        Ok(LinkResult { links: link_sets })
    }

    // -- Convenience methods --

    /// Search the gene database.
    ///
    /// A bare symbol such as "BRCA1" is first looked up as a human gene symbol,
    /// because as free text it matches tens of thousands of records across all
    /// organisms and the gene that was meant is not among the first. If that
    /// finds nothing, or the term is anything but a bare symbol, it is searched
    /// as written.
    pub fn search_gene(&self, term: &str, max: usize) -> Result<SearchResult> {
        if let Some(query) = gene_symbol_query(term) {
            let hit = self.esearch("gene", &query, max)?;
            if !hit.ids.is_empty() {
                return Ok(hit);
            }
        }
        self.esearch("gene", term, max)
    }

    /// Search PubMed.
    pub fn search_pubmed(&self, term: &str, max: usize) -> Result<SearchResult> {
        self.esearch("pubmed", term, max)
    }

    /// Search SNP database.
    pub fn search_snp(&self, term: &str, max: usize) -> Result<SearchResult> {
        self.esearch("snp", term, max)
    }

    /// Search ClinVar.
    pub fn search_clinvar(&self, term: &str, max: usize) -> Result<SearchResult> {
        self.esearch("clinvar", term, max)
    }

    /// Fetch gene summaries (parsed from esummary).
    pub fn fetch_gene_summary(&self, ids: &[&str]) -> Result<Vec<GeneSummary>> {
        let docs = self.esummary("gene", ids)?;
        let mut genes = Vec::new();
        for doc in docs {
            genes.push(GeneSummary {
                id: doc.uid.clone(),
                name: doc
                    .fields
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
                symbol: doc
                    .fields
                    .get("nomenclaturesymbol")
                    .or_else(|| doc.fields.get("name"))
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
                description: doc
                    .fields
                    .get("description")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
                organism: doc
                    .fields
                    .get("organism")
                    .and_then(|v| v.get("scientificname"))
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
                chromosome: doc
                    .fields
                    .get("chromosome")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
                location: doc
                    .fields
                    .get("maplocation")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
                summary: doc
                    .fields
                    .get("summary")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
            });
        }
        Ok(genes)
    }

    /// Fetch a single sequence in FASTA format.
    pub fn fetch_sequence(&self, id: &str) -> Result<String> {
        self.efetch_fasta("nucleotide", &[id])
    }
}

impl Default for NcbiClient {
    fn default() -> Self {
        Self::new()
    }
}

/// The fielded query to try first when `term` looks like a bare gene symbol.
///
/// A symbol is a single word of letters, digits, `-`, `.` or `_` that is not
/// all digits (that would be a Gene ID). Anything with spaces, field tags or
/// wildcards is already a query and is searched as written. Only live
/// records: a record NCBI has retired into another stays searchable, so MYC
/// also gave 731404 and 729194, both now 4609. The browser build has a copy
/// of this in bl-runtime's ncbi_wasm.rs.
fn gene_symbol_query(term: &str) -> Option<String> {
    let symbol = term.trim();
    let is_symbol = !symbol.is_empty()
        && symbol
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
        && !symbol.chars().all(|c| c.is_ascii_digit());
    is_symbol.then(|| format!("{symbol}[sym] AND human[orgn] AND alive[prop]"))
}

/// Minimal URL encoding for query terms.
/// An esearch answer. NCBI answers a refused search (a bad database name,
/// a malformed term) with 200 and an ERROR field instead of a list of IDs.
fn parse_esearch(json: &serde_json::Value) -> Result<SearchResult> {
    require(json, "NCBI", "search results", &["esearchresult.idlist"])?;
    let result = &json["esearchresult"];
    let ids: Vec<String> = result["idlist"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let count = result["count"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let webenv = result["webenv"].as_str().map(String::from);
    let query_key = result["querykey"].as_str().map(String::from);
    Ok(SearchResult {
        ids,
        count,
        webenv,
        query_key,
    })
}

/// An einfo answer: `einforesult.dbinfo` is a list with one entry (older
/// answers gave the object itself).
fn parse_einfo(json: &serde_json::Value, db: &str) -> Result<DbInfo> {
    require(
        json,
        "NCBI",
        "database information",
        &["einforesult.dbinfo"],
    )?;
    let dbinfo = &json["einforesult"]["dbinfo"];
    let info = dbinfo.get(0).unwrap_or(dbinfo);
    require(info, "NCBI", "database information", &["dbname", "count"])?;
    Ok(DbInfo {
        db_name: info["dbname"].as_str().unwrap_or(db).to_string(),
        count: info["count"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0),
        description: info["description"].as_str().unwrap_or_default().to_string(),
    })
}

fn urlencod(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push('+'),
            _ => {
                out.push('%');
                out.push_str(&format!("{b:02X}"));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // Searched as free text, "BRCA1" matches 38,000 gene records across every
    // organism and the first page does not contain human BRCA1 at all. Live
    // records only: without alive[prop], MYC also gave 731404 and 729194,
    // records retired into 4609.
    #[test]
    fn a_bare_symbol_is_first_looked_up_as_a_human_gene_symbol() {
        assert_eq!(
            gene_symbol_query("BRCA1").as_deref(),
            Some("BRCA1[sym] AND human[orgn] AND alive[prop]")
        );
        assert_eq!(
            gene_symbol_query(" HLA-A ").as_deref(),
            Some("HLA-A[sym] AND human[orgn] AND alive[prop]")
        );
        assert!(gene_symbol_query("C9orf72").is_some());
    }

    #[test]
    fn anything_that_is_already_a_query_is_left_alone() {
        // Fielded or boolean queries say what they mean.
        assert_eq!(gene_symbol_query("BRCA1[sym] AND mouse[orgn]"), None);
        assert_eq!(gene_symbol_query("Brca1[Gene Name]"), None);
        // Several words are free text, not a symbol.
        assert_eq!(gene_symbol_query("breast cancer"), None);
        // A number is a Gene ID.
        assert_eq!(gene_symbol_query("672"), None);
        assert_eq!(gene_symbol_query(""), None);
        assert_eq!(gene_symbol_query("TP53*"), None);
    }

    #[test]
    fn test_urlencod_simple() {
        assert_eq!(urlencod("BRCA1"), "BRCA1");
    }

    #[test]
    fn test_urlencod_spaces() {
        assert_eq!(urlencod("human BRCA1"), "human+BRCA1");
    }

    #[test]
    fn test_urlencod_special_chars() {
        let encoded = urlencod("gene[name]");
        assert!(encoded.contains("%5B"));
        assert!(encoded.contains("%5D"));
    }

    #[test]
    fn test_search_result_serde_roundtrip() {
        let sr = SearchResult {
            ids: vec!["672".into(), "675".into()],
            count: 2,
            webenv: Some("MCID_abc".into()),
            query_key: Some("1".into()),
        };
        let json = serde_json::to_value(&sr).unwrap();
        let back: SearchResult = serde_json::from_value(json).unwrap();
        assert_eq!(back.ids, vec!["672", "675"]);
        assert_eq!(back.count, 2);
        assert_eq!(back.webenv.as_deref(), Some("MCID_abc"));
    }

    #[test]
    fn test_gene_summary_from_doc() {
        let fields: serde_json::Map<String, serde_json::Value> = serde_json::from_str(
            r#"{
                "name": "BRCA1",
                "nomenclaturesymbol": "BRCA1",
                "description": "BRCA1 DNA repair associated",
                "organism": {"scientificname": "Homo sapiens"},
                "chromosome": "17",
                "maplocation": "17q21.31",
                "summary": "Tumor suppressor"
            }"#,
        )
        .unwrap();
        let doc = DocSummary {
            uid: "672".into(),
            fields,
        };
        let gs = GeneSummary {
            id: doc.uid.clone(),
            name: doc
                .fields
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            symbol: doc
                .fields
                .get("nomenclaturesymbol")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            description: doc
                .fields
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            organism: doc
                .fields
                .get("organism")
                .and_then(|v| v.get("scientificname"))
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            chromosome: doc
                .fields
                .get("chromosome")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            location: doc
                .fields
                .get("maplocation")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            summary: doc
                .fields
                .get("summary")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
        };
        assert_eq!(gs.id, "672");
        assert_eq!(gs.symbol, "BRCA1");
        assert_eq!(gs.organism, "Homo sapiens");
        assert_eq!(gs.chromosome, "17");
    }

    #[test]
    fn test_db_info_serde() {
        let info = DbInfo {
            db_name: "gene".into(),
            count: 50000,
            description: "Gene database".into(),
        };
        let json = serde_json::to_string(&info).unwrap();
        let back: DbInfo = serde_json::from_str(&json).unwrap();
        assert_eq!(back.db_name, "gene");
        assert_eq!(back.count, 50000);
    }

    #[test]
    fn test_link_result_serde() {
        let lr = LinkResult {
            links: vec![LinkSet {
                dbto: "protein".into(),
                ids: vec!["NP_001".into(), "NP_002".into()],
            }],
        };
        let json = serde_json::to_string(&lr).unwrap();
        let back: LinkResult = serde_json::from_str(&json).unwrap();
        assert_eq!(back.links.len(), 1);
        assert_eq!(back.links[0].dbto, "protein");
        assert_eq!(back.links[0].ids.len(), 2);
    }

    #[test]
    fn test_urlencod_unicode() {
        let encoded = urlencod("\u{00e9}"); // e-acute
                                            // Non-ASCII bytes should be percent-encoded
        assert!(encoded.contains('%'));
        assert!(!encoded.contains('\u{00e9}'));
    }

    #[test]
    fn test_urlencod_empty() {
        assert_eq!(urlencod(""), "");
    }

    // Answers recorded from eutils in December 2026.

    #[test]
    fn a_search_with_no_hits_is_empty_not_an_error() {
        let json: serde_json::Value = serde_json::from_str(
            r#"{"header":{"type":"esearch","version":"0.3"},"esearchresult":{"count":"0","retmax":"0","retstart":"0","idlist":[],"translationset":[],"querytranslation":"(zzzqqqnothing[All Fields])"}}"#,
        )
        .unwrap();
        let result = parse_esearch(&json).unwrap();
        assert_eq!(result.count, 0);
        assert!(result.ids.is_empty());
    }

    /// NCBI answers a bad database name with 200 and an ERROR field; that
    /// was read as "no results".
    #[test]
    fn a_search_ncbi_refused_is_an_error_saying_why() {
        let json: serde_json::Value = serde_json::from_str(
            r#"{"header":{"type":"esearch","version":"0.3"},"esearchresult":{"ERROR":"Invalid db name specified: nosuchdb"}}"#,
        )
        .unwrap();
        let error = parse_esearch(&json).unwrap_err().to_string();
        assert!(
            error.contains("Invalid db name specified: nosuchdb"),
            "{error}"
        );
    }

    /// einfo gives dbinfo as a list; reading it as an object gave a count
    /// of 0 and no description.
    #[test]
    fn database_information_is_read_from_the_list_einfo_gives() {
        let json: serde_json::Value = serde_json::from_str(
            r#"{"header":{"type":"einfo","version":"0.3"},"einforesult":{"dbinfo":[{"dbname":"gene","menuname":"Gene","description":"Gene database","count":"102761533"}]}}"#,
        )
        .unwrap();
        let info = parse_einfo(&json, "gene").unwrap();
        assert_eq!(info.db_name, "gene");
        assert_eq!(info.count, 102761533);
        assert_eq!(info.description, "Gene database");
        let changed: serde_json::Value =
            serde_json::from_str(r#"{"header":{"type":"einfo"},"result":{}}"#).unwrap();
        let error = parse_einfo(&changed, "gene").unwrap_err().to_string();
        assert!(error.contains("einforesult.dbinfo"), "{error}");
    }
}
