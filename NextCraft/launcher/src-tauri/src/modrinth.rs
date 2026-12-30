//! Official Modrinth API v2 client used by the mod catalog and the modpack
//! manager. Only https://api.modrinth.com and https://cdn.modrinth.com are
//! contacted; every file URL is validated before a download starts.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use ureq::Agent;

const API_BASE: &str = "https://api.modrinth.com/v2";
const ALLOWED_DOWNLOAD_HOSTS: &[&str] = &["cdn.modrinth.com", "modrinth.com"];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModrinthHashes {
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub sha512: Option<String>,
    #[serde(default)]
    pub sha256: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModrinthFile {
    pub url: String,
    pub filename: String,
    #[serde(default)]
    pub hashes: Option<ModrinthHashes>,
    #[serde(default)]
    pub size: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModrinthDependency {
    #[serde(default)]
    pub version_id: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub file_name: Option<String>,
    // Modrinth API uses snake_case on input; the launcher wire format is camelCase.
    #[serde(rename(deserialize = "dependency_type"), default)]
    pub dependency_type: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModrinthVersion {
    pub id: String,
    pub name: String,
    pub version_number: String,
    #[serde(default)]
    pub loaders: Vec<String>,
    #[serde(default)]
    pub game_versions: Vec<String>,
    #[serde(default)]
    pub files: Vec<ModrinthFile>,
    #[serde(default)]
    pub dependencies: Vec<ModrinthDependency>,
    #[serde(default)]
    pub date_published: Option<String>,
    /// Release notes shown on the Modrinth version page, when provided.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changelog: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModrinthProject {
    pub id: String,
    pub slug: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    pub author: Option<String>,
    pub icon_url: Option<String>,
    pub downloads: u64,
    pub categories: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
    /// Gallery image URLs from the project page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gallery: Vec<String>,
    /// Follower count (Modrinth "follows").
    #[serde(default)]
    pub followers: u64,
    #[serde(default)]
    pub game_versions: Vec<String>,
    #[serde(default)]
    pub loaders: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModrinthSearchHit {
    pub project_id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub slug: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    pub downloads: u64,
    pub icon_url: Option<String>,
    pub categories: Vec<String>,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModrinthSearchResult {
    pub hits: Vec<ModrinthSearchHit>,
    pub total_hits: u64,
    pub offset: u32,
    pub limit: u32,
}

fn get_json(agent: &Agent, url: &str) -> Result<Value, String> {
    let response = agent
        .get(url)
        .set("User-Agent", crate::download::USER_AGENT)
        .call()
        .map_err(|error| format!("Modrinth request failed for {url}: {error}"))?;
    let status = response.status();
    if !(200..300).contains(&status) {
        return Err(format!("Modrinth returned {status} for {url}"));
    }
    response
        .into_json::<Value>()
        .map_err(|error| format!("failed to parse Modrinth response from {url}: {error}"))
}

/// Ensures a Modrinth download URL points at an official CDN host before the
/// downloader is allowed to touch it.
pub fn is_allowed_download_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.split(':').next().unwrap_or(host);
    ALLOWED_DOWNLOAD_HOSTS.contains(&host)
}

/// Maps the launcher's loader enum onto the Modrinth loader slug.
pub fn loader_slug(loader: crate::instances::LoaderType) -> Option<&'static str> {
    use crate::instances::LoaderType;
    match loader {
        LoaderType::Fabric => Some("fabric"),
        LoaderType::NeoForge => Some("neoforge"),
        LoaderType::Vanilla => None,
    }
}

fn project_from_value(value: &Value) -> Option<ModrinthProject> {
    let str_array = |key: &str| -> Vec<String> {
        value
            .get(key)
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    };
    Some(ModrinthProject {
        id: value.get("id")?.as_str()?.to_string(),
        slug: value
            .get("slug")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        title: value
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        description: value
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_string),
        body: value.get("body").and_then(Value::as_str).map(str::to_string),
        author: value
            .get("author")
            .and_then(Value::as_str)
            .map(str::to_string),
        icon_url: value
            .get("icon_url")
            .and_then(Value::as_str)
            .map(str::to_string),
        downloads: value
            .get("downloads")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        categories: str_array("categories"),
        source_url: value
            .get("source_url")
            .and_then(Value::as_str)
            .map(str::to_string),
        gallery: value
            .get("gallery")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|g| g.get("url").and_then(Value::as_str).map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
        followers: value
            .get("followers")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        game_versions: str_array("game_versions"),
        loaders: str_array("loaders"),
    })
}

fn version_from_value(value: &Value) -> Option<ModrinthVersion> {
    let str_array = |key: &str| -> Vec<String> {
        value
            .get(key)
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    };
    let files = value
        .get("files")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|file| {
                    let hashes = file.get("hashes").and_then(|h| {
                        serde_json::from_value::<ModrinthHashes>(h.clone()).ok()
                    });
                    Some(ModrinthFile {
                        url: file.get("url")?.as_str()?.to_string(),
                        filename: file
                            .get("filename")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        hashes,
                        size: file.get("size").and_then(Value::as_u64),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let dependencies = value
        .get("dependencies")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|dep| {
                    serde_json::from_value::<ModrinthDependency>(dep.clone()).ok()
                })
                .collect()
        })
        .unwrap_or_default();
    Some(ModrinthVersion {
        id: value.get("id")?.as_str()?.to_string(),
        name: value
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        version_number: value
            .get("version_number")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        loaders: str_array("loaders"),
        game_versions: str_array("game_versions"),
        files,
        dependencies,
        date_published: value
            .get("date_published")
            .and_then(Value::as_str)
            .map(str::to_string),
        changelog: value
            .get("changelog")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}

/// Searches the Modrinth project catalog filtered to mods compatible with the
/// given Minecraft version and loader. `sort` is one of: relevance, downloads,
/// follows, newest, updated.
pub fn search_projects(
    agent: &Agent,
    query: &str,
    minecraft_version: &str,
    loader: &str,
    sort: &str,
    limit: u32,
    offset: u32,
) -> Result<ModrinthSearchResult, String> {
    let facets = json!([
        ["project_type:mod"],
        [format!("versions:{minecraft_version}")],
        [format!("categories:{loader}")],
    ]);
    let facets_enc = facets.to_string();
    let url = format!(
        "{API_BASE}/search?query={}&facets={}&index={}&limit={}&offset={}",
        urlencoding(&query),
        urlencoding(&facets_enc),
        urlencoding(sort),
        limit.min(100),
        offset
    );
    let value = get_json(agent, &url)?;
    let hits_raw = value
        .get("hits")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    // Search hits do not carry per-project loader/game-version lists, so we
    // enrich the page with one batched /v2/projects request.
    let ids: Vec<String> = hits_raw
        .iter()
        .filter_map(|hit| hit.get("project_id").and_then(Value::as_str).map(str::to_string))
        .collect();
    let mut enriched: std::collections::HashMap<String, (Vec<String>, Vec<String>)> =
        std::collections::HashMap::new();
    if !ids.is_empty() {
        let ids_json = Value::Array(ids.iter().map(|id| json!(id)).collect()).to_string();
        let projects_url = format!(
            "{API_BASE}/projects?ids={}",
            urlencoding(&ids_json)
        );
        if let Ok(projects) = get_json(agent, &projects_url) {
            if let Some(list) = projects.as_array() {
                for project in list {
                    if let Some(id) = project.get("id").and_then(Value::as_str) {
                        let str_array = |key: &str| -> Vec<String> {
                            project
                                .get(key)
                                .and_then(Value::as_array)
                                .map(|items| {
                                    items
                                        .iter()
                                        .filter_map(Value::as_str)
                                        .map(str::to_string)
                                        .collect()
                                })
                                .unwrap_or_default()
                        };
                        enriched.insert(
                            id.to_string(),
                            (str_array("game_versions"), str_array("loaders")),
                        );
                    }
                }
            }
        }
    }

    let hits = hits_raw
        .iter()
        .filter_map(|hit| {
            let project_id = hit.get("project_id")?.as_str()?.to_string();
            let (game_versions, loaders) = enriched
                .get(&project_id)
                .cloned()
                .unwrap_or_default();
            Some(ModrinthSearchHit {
                project_id,
                title: hit
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                description: hit
                    .get("description")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                slug: hit
                    .get("slug")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                author: hit
                    .get("author")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                downloads: hit
                    .get("downloads")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                icon_url: hit
                    .get("icon_url")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                categories: hit
                    .get("categories")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default(),
                game_versions,
                loaders,
            })
        })
        .collect();

    Ok(ModrinthSearchResult {
        total_hits: value
            .get("total_hits")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        offset,
        limit,
        hits,
    })
}

pub fn get_project(agent: &Agent, id_or_slug: &str) -> Result<ModrinthProject, String> {
    let url = format!("{API_BASE}/project/{}", urlencoding(id_or_slug));
    let value = get_json(agent, &url)?;
    project_from_value(&value).ok_or_else(|| "invalid Modrinth project response".to_string())
}

/// Returns versions of a project compatible with the given Minecraft version
/// and loader slug ("fabric"/"neoforge"). The API returns newest first.
pub fn project_versions(
    agent: &Agent,
    project_id: &str,
    minecraft_version: &str,
    loader: &str,
) -> Result<Vec<ModrinthVersion>, String> {
    let url = format!(
        "{API_BASE}/project/{}/version?game_versions={}&loaders={}",
        urlencoding(project_id),
        urlencoding(&format!("[\"{minecraft_version}\"]")),
        urlencoding(&format!("[\"{loader}\"]")),
    );
    let value = get_json(agent, &url)?;
    let versions = value
        .as_array()
        .ok_or_else(|| "unexpected Modrinth versions response".to_string())?;
    Ok(versions.iter().filter_map(version_from_value).collect())
}

pub fn get_version(agent: &Agent, version_id: &str) -> Result<ModrinthVersion, String> {
    let url = format!("{API_BASE}/version/{}", urlencoding(version_id));
    let value = get_json(agent, &url)?;
    version_from_value(&value).ok_or_else(|| "invalid Modrinth version response".to_string())
}

/// Latest compatible version for a dependency that only pins `project_id`.
pub fn latest_compatible_version(
    agent: &Agent,
    project_id: &str,
    minecraft_version: &str,
    loader: &str,
) -> Result<Option<ModrinthVersion>, String> {
    Ok(project_versions(agent, project_id, minecraft_version, loader)?.into_iter().next())
}

fn urlencoding(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_url_allowlist() {
        assert!(is_allowed_download_url("https://cdn.modrinth.com/data/abc/file.jar"));
        assert!(is_allowed_download_url("https://modrinth.com/mod/x"));
        assert!(!is_allowed_download_url("http://cdn.modrinth.com/x"));
        assert!(!is_allowed_download_url("https://evil.example.com/x.jar"));
        assert!(!is_allowed_download_url("not a url"));
    }

    #[test]
    fn loader_slug_mapping() {
        assert_eq!(loader_slug(crate::instances::LoaderType::Fabric), Some("fabric"));
        assert_eq!(loader_slug(crate::instances::LoaderType::NeoForge), Some("neoforge"));
        assert_eq!(loader_slug(crate::instances::LoaderType::Vanilla), None);
    }

    #[test]
    fn parses_project_and_version() {
        let project = project_from_value(&json!({
            "id": "p1", "slug": "sodium", "title": "Sodium",
            "description": "d", "author": "a", "downloads": 5,
            "icon_url": "https://x/y.png", "categories": ["optimization"],
            "game_versions": ["1.21.1"], "loaders": ["fabric"]
        }))
        .unwrap();
        assert_eq!(project.title, "Sodium");
        assert_eq!(project.loaders, vec!["fabric".to_string()]);

        let version = version_from_value(&json!({
            "id": "v1", "name": "Sodium 0.5", "version_number": "0.5.3",
            "loaders": ["fabric"], "game_versions": ["1.21.1"],
            "files": [{"url": "https://cdn.modrinth.com/f.jar", "filename": "f.jar",
                        "hashes": {"sha1": "aa", "sha512": "bb"}, "size": 10}],
            "dependencies": [{"project_id": "p2", "dependency_type": "required"}]
        }))
        .unwrap();
        assert_eq!(version.files.len(), 1);
        assert_eq!(version.files[0].hashes.as_ref().unwrap().sha512.as_deref(), Some("bb"));
        assert_eq!(version.dependencies[0].dependency_type, "required");
    }
}

// ---------------------------------------------------------------------------
// Stage L16 — standalone catalog (no instance/profile required)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct CatalogQuery {
    /// "mod" or "resourcepack".
    pub project_type: &'static str,
    pub query: String,
    pub minecraft_version: Option<String>,
    pub loader: Option<String>,
    pub category: Option<String>,
    pub sort: String,
    pub limit: u32,
    pub offset: u32,
}

/// Searches the public Modrinth catalog. Every filter is optional — the
/// catalog works with zero installed configurations.
pub fn catalog_search(agent: &Agent, q: &CatalogQuery) -> Result<ModrinthSearchResult, String> {
    let mut facet_groups: Vec<Value> = vec![json!([format!("project_type:{}", q.project_type)])];
    if let Some(v) = q.minecraft_version.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        facet_groups.push(json!([format!("versions:{v}")]));
    }
    if let Some(l) = q.loader.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        facet_groups.push(json!([format!("categories:{l}")]));
    }
    if let Some(c) = q.category.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        facet_groups.push(json!([format!("categories:{c}")]));
    }
    let facets_enc = Value::Array(facet_groups).to_string();
    // Modrinth sort indexes: relevance, downloads, follows, newest, updated.
    let index = match q.sort.as_str() {
        "downloads" => "downloads",
        "follows" => "follows",
        "newest" => "newest",
        "updated" => "updated",
        _ => "relevance",
    };
    let url = format!(
        "{API_BASE}/search?query={}&facets={}&index={}&limit={}&offset={}",
        urlencoding(&q.query),
        urlencoding(&facets_enc),
        index,
        q.limit.min(50),
        q.offset
    );
    let value = get_json(agent, &url)?;
    let hits_raw = value
        .get("hits")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let ids: Vec<String> = hits_raw
        .iter()
        .filter_map(|hit| hit.get("project_id").and_then(Value::as_str).map(str::to_string))
        .collect();
    let mut enriched: std::collections::HashMap<String, (Vec<String>, Vec<String>)> =
        std::collections::HashMap::new();
    if !ids.is_empty() {
        let ids_json = Value::Array(ids.iter().map(|id| json!(id)).collect()).to_string();
        let projects_url = format!("{API_BASE}/projects?ids={}", urlencoding(&ids_json));
        if let Ok(projects) = get_json(agent, &projects_url) {
            if let Some(list) = projects.as_array() {
                for project in list {
                    if let Some(id) = project.get("id").and_then(Value::as_str) {
                        let str_array = |key: &str| -> Vec<String> {
                            project
                                .get(key)
                                .and_then(Value::as_array)
                                .map(|items| {
                                    items
                                        .iter()
                                        .filter_map(Value::as_str)
                                        .map(str::to_string)
                                        .collect()
                                })
                                .unwrap_or_default()
                        };
                        enriched.insert(
                            id.to_string(),
                            (str_array("game_versions"), str_array("loaders")),
                        );
                    }
                }
            }
        }
    }

    let mut hits = Vec::new();
    for hit in &hits_raw {
        let Some(project_id) = hit.get("project_id").and_then(Value::as_str) else {
            continue;
        };
        let (game_versions, loaders) = enriched
            .get(project_id)
            .cloned()
            .unwrap_or_default();
        hits.push(ModrinthSearchHit {
            project_id: project_id.to_string(),
            title: hit
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            description: hit
                .get("description")
                .and_then(Value::as_str)
                .map(str::to_string),
            slug: hit
                .get("slug")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            author: hit
                .get("author")
                .and_then(Value::as_str)
                .map(str::to_string),
            downloads: hit
                .get("downloads")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            icon_url: hit
                .get("icon_url")
                .and_then(Value::as_str)
                .map(str::to_string),
            categories: hit
                .get("categories")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default(),
            game_versions,
            loaders,
        });
    }

    Ok(ModrinthSearchResult {
        hits,
        total_hits: value.get("total_hits").and_then(Value::as_u64).unwrap_or(0),
        offset: q.offset,
        limit: q.limit.min(50),
    })
}

/// All versions of a project, newest first, without compatibility filters —
/// used by the project detail page.
pub fn project_all_versions(agent: &Agent, project_id: &str) -> Result<Vec<ModrinthVersion>, String> {
    let url = format!("{API_BASE}/project/{}/version", urlencoding(project_id));
    let value = get_json(agent, &url)?;
    let versions = value
        .as_array()
        .ok_or_else(|| "unexpected Modrinth versions response".to_string())?;
    Ok(versions.iter().filter_map(version_from_value).collect())
}
