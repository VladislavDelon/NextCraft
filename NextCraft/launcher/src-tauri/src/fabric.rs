//! Fabric metadata access. Loader versions come from the official Fabric
//! Meta API (meta.fabricmc.net); the installer jar comes from the official
//! Fabric Maven repository (maven.fabricmc.net). No third-party sources.

use serde::Deserialize;
use ureq::Agent;

use crate::download::USER_AGENT;

pub const META_BASE: &str = "https://meta.fabricmc.net/v2";
pub const MAVEN_BASE: &str = "https://maven.fabricmc.net/net/fabricmc";
/// Fabric Loader versions for Minecraft 1.21.1 use the `0.x` scheme.
pub const SUPPORTED_MC_VERSION: &str = "1.21.1";

#[derive(Debug, Deserialize)]
struct LoaderEntry {
    loader: LoaderInfo,
}

#[derive(Debug, Deserialize)]
struct LoaderInfo {
    version: String,
    stable: bool,
}

fn fetch_json<T: serde::de::DeserializeOwned>(agent: &Agent, url: &str, what: &str) -> Result<T, String> {
    let response = agent
        .get(url)
        .set("User-Agent", USER_AGENT)
        .call()
        .map_err(|error| format!("failed to fetch {what}: {error}"))?;
    let status = response.status();
    if !(200..300).contains(&status) {
        return Err(format!("{what} returned {status}"));
    }
    response
        .into_json::<T>()
        .map_err(|error| format!("failed to parse {what}: {error}"))
}

/// Lists stable Fabric Loader versions for Minecraft 1.21.1, newest first.
pub fn list_loader_versions(agent: &Agent) -> Result<Vec<String>, String> {
    let url = format!("{META_BASE}/versions/loader/{SUPPORTED_MC_VERSION}");
    let entries: Vec<LoaderEntry> = fetch_json(agent, &url, "Fabric loader versions")?;
    let mut versions: Vec<String> = entries
        .into_iter()
        .filter(|entry| entry.loader.stable)
        .map(|entry| entry.loader.version)
        .collect();
    versions.sort_by(|a, b| compare_versions(b, a));
    versions.dedup();
    Ok(versions)
}

fn version_key(version: &str) -> Vec<u64> {
    version
        .split(|c: char| c == '.' || c == '-' || c == '+')
        .filter_map(|part| part.parse::<u64>().ok())
        .collect()
}

fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    version_key(a).cmp(&version_key(b))
}

/// Latest stable fabric-installer release from the official Maven metadata.
pub fn latest_installer_version(agent: &Agent) -> Result<String, String> {
    let xml = crate::neoforge::fetch_text(
        agent,
        &format!("{MAVEN_BASE}/fabric-installer/maven-metadata.xml"),
        "Fabric installer maven metadata",
    )?;
    let mut best: Option<String> = None;
    let mut rest = xml.as_str();
    while let Some(start) = rest.find("<version>") {
        let after = &rest[start + "<version>".len()..];
        let Some(end) = after.find("</version>") else { break };
        let candidate = &after[..end];
        let stable = candidate
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.');
        if stable
            && best
                .as_deref()
                .map(|b| compare_versions(candidate, b) == std::cmp::Ordering::Greater)
                .unwrap_or(true)
        {
            best = Some(candidate.to_string());
        }
        rest = &after[end + "</version>".len()..];
    }
    best.ok_or_else(|| "Fabric maven metadata contains no stable installer version".to_string())
}

pub fn installer_jar_url(version: &str) -> String {
    format!("{MAVEN_BASE}/fabric-installer/{version}/fabric-installer-{version}.jar")
}

pub fn installer_sha1_url(version: &str) -> String {
    format!("{}.sha1", installer_jar_url(version))
}

/// Validates a Fabric Loader version before it is used in URLs or paths.
pub fn validate_loader_version(version: &str) -> Result<(), String> {
    let ok = !version.is_empty()
        && version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    if ok {
        Ok(())
    } else {
        Err(format!("invalid Fabric loader version: {version:?}"))
    }
}

/// Profile directory name produced by the official Fabric installer:
/// `fabric-loader-<loader>-<mc>` (loader version comes FIRST — verified
/// against real installer output).
pub fn profile_id(loader_version: &str, mc_version: &str) -> String {
    format!("fabric-loader-{loader_version}-{mc_version}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_newest_first() {
        let mut versions = vec![
            "0.16.9".to_string(),
            "0.16.10".to_string(),
            "0.15.11".to_string(),
            "0.17.0-beta.1".to_string(),
        ];
        versions.sort_by(|a, b| compare_versions(b, a));
        assert_eq!(versions[0], "0.17.0-beta.1");
        assert_eq!(versions[1], "0.16.10");
        assert_eq!(versions[2], "0.16.9");
    }

    #[test]
    fn validates_loader_versions() {
        assert!(validate_loader_version("0.16.9").is_ok());
        assert!(validate_loader_version("0.17.0-beta.1").is_ok());
        assert!(validate_loader_version("../../etc").is_err());
        assert!(validate_loader_version("").is_err());
        assert!(validate_loader_version("0.16.9 ").is_err());
    }

    #[test]
    fn builds_profile_id() {
        assert_eq!(
            profile_id("0.16.9", "1.21.1"),
            "fabric-loader-0.16.9-1.21.1"
        );
    }
}
