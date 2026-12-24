//! NeoForge metadata access. All data comes from the official NeoForge
//! Maven repository (https://maven.neoforged.net); no third-party sources.

use ureq::Agent;

use crate::download::USER_AGENT;

pub const MAVEN_BASE: &str = "https://maven.neoforged.net/releases/net/neoforged/neoforge";
/// NeoForge versions for Minecraft 1.21.1 use the `21.1.x` scheme.
pub const MC_1211_PREFIX: &str = "21.1.";

pub(crate) fn fetch_text(agent: &Agent, url: &str, what: &str) -> Result<String, String> {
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
        .into_string()
        .map_err(|error| format!("failed to read {what}: {error}"))
}

/// Lists stable NeoForge releases for Minecraft 1.21.1 (`21.1.x`), newest
/// first. Prerelease/beta suffixes are excluded.
pub fn list_versions(agent: &Agent) -> Result<Vec<String>, String> {
    let xml = fetch_text(agent, &format!("{MAVEN_BASE}/maven-metadata.xml"), "NeoForge maven metadata")?;
    let mut versions = Vec::new();
    let mut rest = xml.as_str();
    while let Some(start) = rest.find("<version>") {
        let after = &rest[start + "<version>".len()..];
        let Some(end) = after.find("</version>") else {
            break;
        };
        let candidate = &after[..end];
        if is_stable_1211(candidate) {
            versions.push(candidate.to_string());
        }
        rest = &after[end + "</version>".len()..];
    }
    versions.sort_by(|a, b| compare_versions(b, a));
    versions.dedup();
    Ok(versions)
}

fn is_stable_1211(version: &str) -> bool {
    let Some(rest) = version.strip_prefix(MC_1211_PREFIX) else {
        return false;
    };
    !rest.is_empty()
        && rest
            .split('.')
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
}

fn version_key(version: &str) -> Vec<u64> {
    version
        .split('.')
        .filter_map(|part| part.parse::<u64>().ok())
        .collect()
}

fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    version_key(a).cmp(&version_key(b))
}

pub fn installer_jar_url(version: &str) -> String {
    format!("{MAVEN_BASE}/{version}/neoforge-{version}-installer.jar")
}

pub fn installer_sha1_url(version: &str) -> String {
    format!("{}.sha1", installer_jar_url(version))
}

/// Validates a NeoForge version string before it is used in URLs or paths.
pub fn validate_version(version: &str) -> Result<(), String> {
    if is_stable_1211(version) {
        Ok(())
    } else {
        Err(format!(
            "unsupported NeoForge version {version:?}; expected a stable 21.1.x release for Minecraft 1.21.1"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_filtering() {
        assert!(is_stable_1211("21.1.268"));
        assert!(is_stable_1211("21.1.0"));
        assert!(!is_stable_1211("21.2.0"));
        assert!(!is_stable_1211("20.6.1"));
        assert!(!is_stable_1211("21.1.268-beta"));
        assert!(!is_stable_1211("21.1."));
        assert!(validate_version("21.1.268").is_ok());
        assert!(validate_version("../../etc").is_err());
    }

    #[test]
    fn sorts_newest_first() {
        let mut versions = vec![
            "21.1.10".to_string(),
            "21.1.2".to_string(),
            "21.1.268".to_string(),
        ];
        versions.sort_by(|a, b| compare_versions(b, a));
        assert_eq!(versions, vec!["21.1.268", "21.1.10", "21.1.2"]);
    }
}
