//! Galaxy ToolShed client.
//!
//! Read-only access to the Galaxy ToolShed repository catalog at
//! <https://toolshed.g2.bx.psu.edu>

use serde::{Deserialize, Serialize};

use crate::client::BaseClient;
use crate::config;
use crate::error::{ApiError, Result};

fn base_url() -> String {
    config::resolve_url("galaxy_toolshed", "https://toolshed.g2.bx.psu.edu")
}

/// Read a string field that the ToolShed does not type consistently.
///
/// `approved` comes back as the string "yes" from some endpoints and as a JSON
/// bool from search hits, and date fields are sometimes null. Deserializing
/// straight into String fails the whole response on any of those, so coerce
/// instead: a bool becomes "true"/"false", null becomes empty.
fn de_loose_string<'de, D>(deserializer: D) -> std::result::Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::String(s) => s,
        serde_json::Value::Null => String::new(),
        serde_json::Value::Bool(b) => b.to_string(),
        other => other.to_string(),
    })
}

/// Galaxy ToolShed API client (read-only).
pub struct GalaxyToolShedClient {
    base: BaseClient,
}

// ---------------------------------------------------------------------------
// Response types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Repository {
    #[serde(default, deserialize_with = "de_loose_string")]
    pub id: String,
    #[serde(default, deserialize_with = "de_loose_string")]
    pub name: String,
    #[serde(
        default,
        alias = "repo_owner_username",
        deserialize_with = "de_loose_string"
    )]
    pub owner: String,
    #[serde(default, deserialize_with = "de_loose_string")]
    pub description: String,
    #[serde(rename = "type", default, deserialize_with = "de_loose_string")]
    pub type_: String,
    #[serde(default, deserialize_with = "de_loose_string")]
    pub remote_repository_url: String,
    #[serde(default, deserialize_with = "de_loose_string")]
    pub homepage_url: String,
    #[serde(default)]
    pub times_downloaded: u64,
    #[serde(default, deserialize_with = "de_loose_string")]
    pub approved: String,
    #[serde(
        default,
        alias = "update_time",
        alias = "full_last_updated",
        deserialize_with = "de_loose_string"
    )]
    pub last_updated: String,
    #[serde(default, deserialize_with = "de_loose_string")]
    pub create_time: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Category {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
}

// ---------------------------------------------------------------------------
// Implementation
// ---------------------------------------------------------------------------

impl GalaxyToolShedClient {
    pub fn new() -> Self {
        GalaxyToolShedClient {
            base: BaseClient::new(),
        }
    }

    pub fn with_client(base: BaseClient) -> Self {
        GalaxyToolShedClient { base }
    }

    /// Search repositories by query string.
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<Repository>> {
        let url = search_url(&base_url(), query, limit);
        let json = self.base.get_json(&url)?;
        let mut repos = parse_repos_array(&json, &url)?;
        repos.truncate(limit);
        Ok(repos)
    }

    /// List repositories with pagination.
    pub fn list(&self, limit: usize, offset: usize) -> Result<Vec<Repository>> {
        let base = base_url();
        // The Galaxy ToolShed API doesn't have native pagination params on
        // /api/repositories, so we fetch all and slice manually.
        let url = format!("{base}/api/repositories");
        let json = self.base.get_json(&url)?;
        let repos = parse_repos_array(&json, &url)?;
        let end = repos.len().min(offset + limit);
        let start = repos.len().min(offset);
        Ok(repos[start..end].to_vec())
    }

    /// List popular repositories sorted by download count (descending).
    pub fn popular(&self, limit: usize) -> Result<Vec<Repository>> {
        let base = base_url();
        let url = format!("{base}/api/repositories");
        let json = self.base.get_json(&url)?;
        let mut repos = parse_repos_array(&json, &url)?;
        repos.sort_by(|a, b| b.times_downloaded.cmp(&a.times_downloaded));
        repos.truncate(limit);
        Ok(repos)
    }

    /// Get repository info by owner and name.
    pub fn repository_info(&self, owner: &str, name: &str) -> Result<Repository> {
        let base = base_url();
        let url = format!(
            "{base}/api/repositories?owner={}&name={}",
            crate::client::percent_encode(owner),
            crate::client::percent_encode(name)
        );
        let json = self.base.get_json(&url)?;
        let repos = parse_repos_array(&json, &url)?;
        repos.into_iter().next().ok_or_else(|| ApiError::Parse {
            context: url,
            source: format!("no repository found for {owner}/{name}"),
        })
    }

    /// List tool categories.
    pub fn categories(&self) -> Result<Vec<Category>> {
        let base = base_url();
        let url = format!("{base}/api/categories");
        let json = self.base.get_json(&url)?;
        serde_json::from_value(json).map_err(|e| ApiError::Parse {
            context: url,
            source: e.to_string(),
        })
    }
}

impl Default for GalaxyToolShedClient {
    fn default() -> Self {
        Self::new()
    }
}

/// Parse a repository list from either shape the ToolShed returns.
///
/// `/api/repositories` answers with a bare array, but the same path with `?q=`
/// answers with a search envelope — `{total_results, page, hits: [{score,
/// repository}]}` — and the repository inside a hit names the owner
/// `repo_owner_username` rather than `owner`. Assuming the array shape made
/// `galaxy_search()` fail outright with "invalid type: map, expected a
/// sequence".
/// The search address. The ToolShed returns 10 results a page unless asked
/// for more, so without `page_size` a larger `limit` was never met.
fn search_url(base: &str, query: &str, limit: usize) -> String {
    format!(
        "{base}/api/repositories?q={}&page_size={}",
        crate::client::percent_encode(query),
        limit.clamp(1, 1000)
    )
}

fn parse_repos_array(json: &serde_json::Value, url: &str) -> Result<Vec<Repository>> {
    let payload = match json.get("hits") {
        Some(hits) => serde_json::Value::Array(
            hits.as_array()
                .map(|items| {
                    items
                        .iter()
                        .map(|hit| {
                            hit.get("repository")
                                .cloned()
                                .unwrap_or_else(|| hit.clone())
                        })
                        .collect()
                })
                .unwrap_or_default(),
        ),
        None => json.clone(),
    };
    serde_json::from_value(payload).map_err(|e| ApiError::Parse {
        context: url.to_string(),
        source: e.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_repository_deserialize() {
        let json: serde_json::Value = serde_json::from_str(
            r#"{
                "id": "abc123",
                "name": "bwa",
                "owner": "devteam",
                "description": "BWA short read aligner",
                "type": "unrestricted",
                "remote_repository_url": "https://github.com/galaxyproject/tools-iuc",
                "homepage_url": "",
                "times_downloaded": 123456,
                "approved": "yes",
                "last_updated": "2024-01-15T10:30:00Z",
                "create_time": "2015-03-20T08:00:00Z"
            }"#,
        )
        .unwrap();
        let repo: Repository = serde_json::from_value(json).unwrap();
        assert_eq!(repo.name, "bwa");
        assert_eq!(repo.owner, "devteam");
        assert_eq!(repo.times_downloaded, 123456);
        assert_eq!(repo.type_, "unrestricted");
        assert_eq!(repo.approved, "yes");
    }

    #[test]
    fn test_repository_defaults() {
        let json: serde_json::Value = serde_json::from_str(r#"{"id": "x"}"#).unwrap();
        let repo: Repository = serde_json::from_value(json).unwrap();
        assert_eq!(repo.id, "x");
        assert_eq!(repo.name, "");
        assert_eq!(repo.times_downloaded, 0);
        assert_eq!(repo.type_, "");
    }

    #[test]
    fn test_category_deserialize() {
        let json: serde_json::Value = serde_json::from_str(
            r#"{
                "id": "abc123",
                "name": "Assembly",
                "description": "Tools for genome assembly"
            }"#,
        )
        .unwrap();
        let cat: Category = serde_json::from_value(json).unwrap();
        assert_eq!(cat.name, "Assembly");
        assert_eq!(cat.description, "Tools for genome assembly");
    }

    #[test]
    fn test_category_defaults() {
        let json: serde_json::Value = serde_json::from_str(r#"{}"#).unwrap();
        let cat: Category = serde_json::from_value(json).unwrap();
        assert_eq!(cat.name, "");
        assert_eq!(cat.description, "");
    }

    #[test]
    fn test_parse_repos_array() {
        let json: serde_json::Value = serde_json::from_str(
            r#"[{"id": "1", "name": "bwa", "owner": "devteam"}, {"id": "2", "name": "samtools", "owner": "iuc"}]"#,
        )
        .unwrap();
        let repos = parse_repos_array(&json, "test").unwrap();
        assert_eq!(repos.len(), 2);
        assert_eq!(repos[0].name, "bwa");
        assert_eq!(repos[1].name, "samtools");
    }
}

#[cfg(test)]
mod audit_tests {
    use super::*;

    #[test]
    fn the_search_asks_for_as_many_results_as_the_limit() {
        let url = search_url("https://toolshed.g2.bx.psu.edu", "bwa", 30);
        assert_eq!(
            url,
            "https://toolshed.g2.bx.psu.edu/api/repositories?q=bwa&page_size=30"
        );
        assert!(search_url("https://x", "bwa", 0).ends_with("page_size=1"));
    }
}

#[cfg(test)]
mod encoding_tests {
    use super::*;

    #[test]
    fn a_search_cannot_add_its_own_parameters() {
        let url = search_url("https://x", "bwa mem&page_size=1#top", 5);
        assert_eq!(
            url,
            "https://x/api/repositories?q=bwa%20mem%26page_size%3D1%23top&page_size=5"
        );
    }
}
