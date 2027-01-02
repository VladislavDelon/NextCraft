use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use walkdir::WalkDir;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct JavaInfo {
    pub path: String,
    pub version: String,
    pub spec_version: u32,
    pub compatible: bool,
    pub managed: bool,
    pub source: String,
}

pub fn required_java_major(mc_version: &str) -> Result<u32, String> {
    let parts: Vec<&str> = mc_version.trim().split('.').collect();
    if parts.len() < 2 {
        return Err(format!("unsupported Minecraft version: {mc_version}"));
    }
    let major: u32 = parts[0]
        .parse()
        .map_err(|_| format!("unsupported Minecraft version: {mc_version}"))?;
    let minor: u32 = parts[1]
        .parse()
        .map_err(|_| format!("unsupported Minecraft version: {mc_version}"))?;
    let patch: u32 = parts.get(2).and_then(|value| value.parse().ok()).unwrap_or(0);

    if major != 1 {
        return Err(format!("unsupported Minecraft version: {mc_version}"));
    }
    if minor > 20 || (minor == 20 && patch >= 5) {
        Ok(21)
    } else if minor >= 17 {
        Ok(17)
    } else {
        Ok(8)
    }
}

fn spec_major(spec: &str) -> u32 {
    let trimmed = spec.trim();
    if let Some(rest) = trimmed.strip_prefix("1.") {
        return rest.split('.').next().and_then(|v| v.parse().ok()).unwrap_or(8);
    }
    trimmed
        .split('.')
        .next()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
}

fn parse_probe(output: &str) -> Option<(String, u32)> {
    let mut java_version = None;
    let mut spec_version = None;
    for line in output.lines() {
        let line = line.trim();
        if let Some(value) = line.strip_prefix("java.version") {
            if let Some((_, value)) = value.split_once('=') {
                java_version = Some(value.trim().to_string());
            }
        }
        if let Some(value) = line.strip_prefix("java.specification.version") {
            if let Some((_, value)) = value.split_once('=') {
                spec_version = Some(spec_major(value));
            }
        }
    }
    match (java_version, spec_version) {
        (Some(version), Some(spec)) => Some((version, spec)),
        _ => None,
    }
}

fn probe_command(program: &Path) -> Result<(String, u32), String> {
    let output = crate::procutil::no_window(&mut Command::new(program))
        .args(["-XshowSettings:properties", "-version"])
        .output()
        .map_err(|error| format!("failed to run {}: {error}", program.display()))?;
    if !output.status.success() {
        return Err(format!("{} exited with {}", program.display(), output.status));
    }
    let mut text = String::from_utf8_lossy(&output.stdout).to_string();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    parse_probe(&text).ok_or_else(|| format!("could not parse Java version from {}", program.display()))
}

fn java_info(path: PathBuf, source: &str, managed: bool, required: u32) -> Option<JavaInfo> {
    let (version, spec) = probe_command(&path).ok()?;
    Some(JavaInfo {
        compatible: spec >= required,
        path: path.display().to_string(),
        version,
        spec_version: spec,
        managed,
        source: source.to_string(),
    })
}

fn push_unique(candidates: &mut Vec<PathBuf>, path: PathBuf) {
    if path.exists() && !candidates.contains(&path) {
        candidates.push(path);
    }
}

fn system_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    let parents = [
        r"C:\Program Files\Eclipse Adoptium",
        r"C:\Program Files\Java",
        r"C:\Program Files\Microsoft",
        r"C:\Program Files\Amazon Corretto",
        r"C:\Program Files\Zulu",
        r"C:\Program Files\BellSoft",
        r"C:\Program Files\Common Files\Oracle\Java",
    ];
    for parent in parents {
        let Ok(entries) = std::fs::read_dir(parent) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                push_unique(&mut candidates, path.join("bin").join("java.exe"));
            }
        }
    }
    candidates
}

pub fn detect_java(java_dir: &Path, required_major: u32) -> Vec<JavaInfo> {
    let mut found: Vec<JavaInfo> = Vec::new();
    let mut seen = std::collections::HashSet::new();

    let mut push = |info: Option<JavaInfo>| {
        if let Some(info) = info {
            let key = info.path.to_lowercase();
            if seen.insert(key) {
                found.push(info);
            }
        }
    };

    if let Ok(java_home) = std::env::var("JAVA_HOME") {
        if !java_home.trim().is_empty() {
            push(java_info(
                PathBuf::from(java_home).join("bin").join("java.exe"),
                "JAVA_HOME",
                false,
                required_major,
            ));
        }
    }

    if let Ok((version, spec)) = probe_command(Path::new("java")) {
        push(Some(JavaInfo {
            compatible: spec >= required_major,
            path: "java".to_string(),
            version,
            spec_version: spec,
            managed: false,
            source: "PATH".to_string(),
        }));
    }

    if java_dir.exists() {
        for entry in WalkDir::new(java_dir).max_depth(3).into_iter().flatten() {
            let path = entry.path();
            if path.file_name().and_then(|name| name.to_str()) == Some("java.exe")
                && path.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()) == Some("bin")
            {
                push(java_info(path.to_path_buf(), "managed", true, required_major));
            }
        }
    }

    for candidate in system_candidates() {
        push(java_info(candidate, "system", false, required_major));
    }

    found.sort_by(|a, b| {
        b.compatible
            .cmp(&a.compatible)
            .then_with(|| b.spec_version.cmp(&a.spec_version))
            .then_with(|| a.path.cmp(&b.path))
    });
    found
}

/// Probing `java -version` boots a whole JVM (~seconds on a busy machine), so
/// validated manual paths are memoized. The cache key includes the binary's
/// mtime — swapping the executable re-probes automatically.
fn validated_cache() -> &'static Mutex<HashMap<String, (u64, JavaInfo)>> {
    static CACHE: OnceLock<Mutex<HashMap<String, (u64, JavaInfo)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn validate_java_path(path: &str, required_major: u32) -> Result<JavaInfo, String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("java path is empty".to_string());
    }
    let candidate = PathBuf::from(trimmed);
    let stamp = std::fs::metadata(&candidate)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|dur| dur.as_secs());
    if stamp.is_none() {
        return Err(format!("java executable does not exist: {trimmed}"));
    }
    if let Some(hit) = validated_cache().lock().expect("java cache lock").get(trimmed) {
        if hit.0 == stamp.unwrap_or(0) {
            return Ok(hit.1.clone());
        }
    }
    let info = java_info(candidate, "manual", false, required_major)
        .ok_or_else(|| format!("could not determine Java version for {trimmed}"))?;
    validated_cache()
        .lock()
        .expect("java cache lock")
        .insert(trimmed.to_string(), (stamp.unwrap_or(0), info.clone()));
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn required_java_for_1_21_1_is_21() {
        assert_eq!(required_java_major("1.21.1").unwrap(), 21);
        assert_eq!(required_java_major("1.21.4").unwrap(), 21);
        assert_eq!(required_java_major("1.20.1").unwrap(), 17);
        assert_eq!(required_java_major("1.20.5").unwrap(), 21);
        assert!(required_java_major("2.0.0").is_err());
        assert!(required_java_major("abc").is_err());
    }

    #[test]
    fn spec_major_parses_modern_and_legacy_versions() {
        assert_eq!(spec_major("21"), 21);
        assert_eq!(spec_major("17.0.1"), 17);
        assert_eq!(spec_major("1.8"), 8);
        assert_eq!(spec_major("11.0.2"), 11);
    }

    #[test]
    fn parse_probe_reads_properties_output() {
        let output = "java.version = 21.0.13\njava.specification.version = 21\n";
        let (version, spec) = parse_probe(output).expect("parse");
        assert_eq!(version, "21.0.13");
        assert_eq!(spec, 21);
    }
}
