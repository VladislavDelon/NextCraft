use serde_json::Value;
use ureq::Agent;

use crate::download::USER_AGENT;

pub const VERSION_MANIFEST_URL: &str =
    "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";

#[derive(Clone, Debug)]
pub struct LibraryArtifact {
    pub name: String,
    pub path: String,
    pub url: String,
    pub sha1: String,
    pub size: u64,
    pub is_native: bool,
}

#[derive(Clone, Debug)]
pub struct AssetObject {
    pub hash: String,
    pub size: u64,
}

fn get<'a>(value: &'a Value, path: &[&str]) -> Option<&'a Value> {
    let mut current = value;
    for key in path {
        current = current.get(*key)?;
    }
    Some(current)
}

fn as_u64(value: Option<&Value>) -> Option<u64> {
    value.and_then(Value::as_u64)
}

fn as_str(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(str::to_string)
}

fn fetch_json(agent: &Agent, url: &str, what: &str) -> Result<Value, String> {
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
        .into_json::<Value>()
        .map_err(|error| format!("failed to parse {what}: {error}"))
}

pub fn fetch_version_manifest(agent: &Agent) -> Result<Value, String> {
    fetch_json(agent, VERSION_MANIFEST_URL, "version manifest")
}

pub fn find_version_url(manifest: &Value, version: &str) -> Result<String, String> {
    let versions = manifest
        .get("versions")
        .and_then(Value::as_array)
        .ok_or_else(|| "version manifest has no versions".to_string())?;
    for entry in versions {
        if entry.get("id").and_then(Value::as_str) == Some(version) {
            return entry
                .get("url")
                .and_then(Value::as_str)
                .map(str::to_string)
                .ok_or_else(|| format!("version {version} has no url"));
        }
    }
    Err(format!("version {version} not found in manifest"))
}

pub fn fetch_version_json(agent: &Agent, url: &str) -> Result<Value, String> {
    fetch_json(agent, url, "version json")
}

pub fn client_download(version: &Value) -> Result<(String, String, u64), String> {
    let client = get(version, &["downloads", "client"])
        .ok_or_else(|| "version json has no downloads.client".to_string())?;
    let sha1 = as_str(client.get("sha1")).ok_or("client sha1 missing")?;
    let url = as_str(client.get("url")).ok_or("client url missing")?;
    let size = as_u64(client.get("size")).ok_or("client size missing")?;
    Ok((sha1, url, size))
}

pub fn asset_index(version: &Value) -> Result<(String, String, String, u64), String> {
    let index = get(version, &["assetIndex"])
        .ok_or_else(|| "version json has no assetIndex".to_string())?;
    let id = as_str(index.get("id")).ok_or("assetIndex id missing")?;
    let url = as_str(index.get("url")).ok_or("assetIndex url missing")?;
    let sha1 = as_str(index.get("sha1")).ok_or("assetIndex sha1 missing")?;
    let size = as_u64(index.get("size")).ok_or("assetIndex size missing")?;
    Ok((id, url, sha1, size))
}

pub fn required_java(version: &Value) -> Result<u32, String> {
    get(version, &["javaVersion", "majorVersion"])
        .and_then(Value::as_u64)
        .map(|value| value as u32)
        .ok_or_else(|| "version json has no javaVersion.majorVersion".to_string())
}

fn feature_enabled(_feature: &str) -> bool {
    false
}

fn condition_matches(rule: &Value) -> bool {
    if let Some(features) = rule.get("features").and_then(Value::as_object) {
        for (feature, required) in features {
            let required = required.as_bool().unwrap_or(false);
            if feature_enabled(feature) != required {
                return false;
            }
        }
    }
    if let Some(nested) = rule.get("rules").and_then(Value::as_array) {
        for sub in nested {
            if !condition_matches(sub) {
                return false;
            }
        }
    }
    if let Some(os) = rule.get("os") {
        if let Some(name) = os.get("name").and_then(Value::as_str) {
            if name != "windows" {
                return false;
            }
        }
        if let Some(arch) = os.get("arch").and_then(Value::as_str) {
            if !matches!(arch, "x86_64" | "amd64" | "x64") {
                return false;
            }
        }
    }
    true
}

pub fn rules_allow(library: &Value) -> bool {
    let Some(rules) = library.get("rules").and_then(Value::as_array) else {
        return true;
    };
    // Mojang semantics: when a rules list is present, entries are disallowed
    // unless a matching rule explicitly allows them; the last matching rule wins.
    let mut allowed = false;
    for rule in rules {
        if condition_matches(rule) {
            allowed = rule.get("action").and_then(Value::as_str) == Some("allow");
        }
    }
    allowed
}

fn artifact_from(value: &Value, name: &str, is_native: bool) -> Option<LibraryArtifact> {
    let path = as_str(value.get("path"))?;
    let url = as_str(value.get("url"))?;
    let sha1 = as_str(value.get("sha1"))?;
    let size = as_u64(value.get("size"))?;
    Some(LibraryArtifact {
        name: name.to_string(),
        path,
        url,
        sha1,
        size,
        is_native,
    })
}

fn artifact_from_opt(value: Option<&Value>, name: &str, is_native: bool) -> Option<LibraryArtifact> {
    artifact_from(value?, name, is_native)
}

fn is_windows_x64_native_classifier(classifier: &str) -> bool {
    matches!(
        classifier,
        "natives-windows" | "natives-windows-x86_64" | "natives-windows-x64"
    )
}

pub fn library_artifacts(version: &Value) -> Vec<LibraryArtifact> {
    let mut artifacts = Vec::new();
    let Some(libraries) = version.get("libraries").and_then(Value::as_array) else {
        return artifacts;
    };
    for library in libraries {
        if !rules_allow(library) {
            continue;
        }
        let name = library
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        let Some(downloads) = library.get("downloads") else {
            continue;
        };
        if let Some(artifact) = artifact_from_opt(downloads.get("artifact"), &name, false) {
            artifacts.push(artifact);
        }
        if let Some(classifiers) = downloads.get("classifiers").and_then(Value::as_object) {
            for (classifier, value) in classifiers {
                if is_windows_x64_native_classifier(classifier) {
                    if let Some(artifact) = artifact_from_opt(Some(value), &name, true) {
                        artifacts.push(artifact);
                    }
                }
            }
        }
    }
    artifacts
}

pub fn asset_objects(index: &Value) -> Vec<AssetObject> {
    let mut objects = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let Some(map) = index.get("objects").and_then(Value::as_object) else {
        return objects;
    };
    for value in map.values() {
        let Some(hash) = as_str(value.get("hash")) else {
            continue;
        };
        if !seen.insert(hash.clone()) {
            continue;
        }
        let size = as_u64(value.get("size")).unwrap_or(0);
        objects.push(AssetObject { hash, size });
    }
    objects
}

pub fn asset_url(hash: &str) -> String {
    format!(
        "https://resources.download.minecraft.net/{}/{}",
        &hash[..2.min(hash.len())],
        hash
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn version_json() -> Value {
        json!({
            "id": "1.21.1",
            "javaVersion": { "majorVersion": 21 },
            "assetIndex": {
                "id": "17",
                "url": "https://piston-meta.mojang.com/v1/packages/abc/index.json",
                "sha1": "abc123",
                "size": 1234
            },
            "downloads": {
                "client": {
                    "sha1": "clientsha",
                    "size": 100,
                    "url": "https://piston-data.mojang.com/client.jar"
                }
            },
            "libraries": [
                {
                    "name": "com.example:lib:1.0",
                    "downloads": {
                        "artifact": {
                            "path": "com/example/lib/1.0/lib-1.0.jar",
                            "url": "https://libraries.minecraft.net/lib.jar",
                            "sha1": "libsha",
                            "size": 50
                        }
                    }
                },
                {
                    "name": "com.example:native:1.0",
                    "rules": [
                        { "action": "allow", "os": { "name": "windows" } },
                        { "action": "disallow", "os": { "name": "osx" } }
                    ],
                    "downloads": {
                        "artifact": {
                            "path": "com/example/native/1.0/native-1.0.jar",
                            "url": "https://libraries.minecraft.net/native.jar",
                            "sha1": "nativesha",
                            "size": 60
                        },
                        "classifiers": {
                            "natives-windows": {
                                "path": "com/example/native/1.0/native-1.0-natives-windows.jar",
                                "url": "https://libraries.minecraft.net/native-win.jar",
                                "sha1": "nativeswinsha",
                                "size": 70
                            },
                            "natives-windows-arm64": {
                                "path": "com/example/native/1.0/native-1.0-natives-windows-arm64.jar",
                                "url": "https://libraries.minecraft.net/native-win-arm64.jar",
                                "sha1": "nativearm64sha",
                                "size": 70
                            },
                            "natives-linux": {
                                "path": "com/example/native/1.0/native-1.0-natives-linux.jar",
                                "url": "https://libraries.minecraft.net/native-linux.jar",
                                "sha1": "nativelinuxsha",
                                "size": 70
                            }
                        }
                    }
                },
                {
                    "name": "com.example:osx-only:1.0",
                    "rules": [
                        { "action": "allow", "os": { "name": "osx" } },
                        { "action": "disallow", "os": { "name": "windows" } },
                        { "action": "disallow", "os": { "name": "linux" } }
                    ],
                    "downloads": {
                        "artifact": {
                            "path": "com/example/osx/1.0/osx-1.0.jar",
                            "url": "https://libraries.minecraft.net/osx.jar",
                            "sha1": "osxsha",
                            "size": 10
                        }
                    }
                },
                {
                    "name": "com.example:feature-gated:1.0",
                    "rules": [
                        { "action": "allow", "features": { "has_demo": true } },
                        { "action": "disallow", "features": { "has_demo": false } }
                    ],
                    "downloads": {
                        "artifact": {
                            "path": "com/example/feature/1.0/feature-1.0.jar",
                            "url": "https://libraries.minecraft.net/feature.jar",
                            "sha1": "featuresha",
                            "size": 10
                        }
                    }
                }
            ]
        })
    }

    #[test]
    fn parses_client_index_and_java() {
        let version = version_json();
        assert_eq!(client_download(&version).unwrap().0, "clientsha");
        let (id, _url, sha1, size) = asset_index(&version).unwrap();
        assert_eq!(id, "17");
        assert_eq!(sha1, "abc123");
        assert_eq!(size, 1234);
        assert_eq!(required_java(&version).unwrap(), 21);
    }

    #[test]
    fn library_rules_select_windows_artifacts() {
        let artifacts = library_artifacts(&version_json());
        let paths: Vec<&str> = artifacts.iter().map(|a| a.path.as_str()).collect();
        assert!(paths.contains(&"com/example/lib/1.0/lib-1.0.jar"));
        assert!(paths.contains(&"com/example/native/1.0/native-1.0.jar"));
        assert!(paths.contains(&"com/example/native/1.0/native-1.0-natives-windows.jar"));
        assert!(!paths.contains(&"com/example/native/1.0/native-1.0-natives-linux.jar"));
        assert!(!paths.contains(&"com/example/native/1.0/native-1.0-natives-windows-arm64.jar"));
        assert!(!paths.contains(&"com/example/osx/1.0/osx-1.0.jar"));
        assert!(!paths.contains(&"com/example/feature/1.0/feature-1.0.jar"));
        let native = artifacts
            .iter()
            .find(|a| a.path.contains("natives-windows"))
            .expect("native artifact");
        assert!(native.is_native);
        let main = artifacts
            .iter()
            .find(|a| a.path == "com/example/native/1.0/native-1.0.jar")
            .expect("main artifact");
        assert!(!main.is_native);
    }

    #[test]
    fn asset_objects_and_url() {
        let index = json!({
            "objects": {
                "minecraft/sounds/a.ogg": { "hash": "abcdef0123456789", "size": 10 },
                "minecraft/textures/b.png": { "hash": "0123456789abcdef", "size": 20 }
            }
        });
        let objects = asset_objects(&index);
        assert_eq!(objects.len(), 2);
        assert_eq!(asset_url("abcdef0123456789"), "https://resources.download.minecraft.net/ab/abcdef0123456789");
    }
}
