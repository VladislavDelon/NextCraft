use std::path::PathBuf;

pub const SUBDIRS: &[&str] = &[
    "settings",
    "logs",
    "shared/versions",
    "shared/libraries",
    "shared/assets",
    "shared/java",
    "shared/natives",
    "instances",
    "backups",
];

pub fn data_root() -> Result<PathBuf, String> {
    let appdata = std::env::var_os("APPDATA")
        .ok_or_else(|| "APPDATA environment variable is not set".to_string())?;
    Ok(PathBuf::from(appdata).join("NextCraft"))
}

pub fn data_root_exists() -> Result<(PathBuf, bool), String> {
    let root = data_root()?;
    Ok((root.clone(), root.exists()))
}

pub fn ensure_data_root() -> Result<(PathBuf, bool, Vec<String>), String> {
    let (root, existed) = data_root_exists()?;
    let mut created = Vec::new();
    for rel in SUBDIRS {
        let dir = root.join(rel);
        if !dir.exists() {
            std::fs::create_dir_all(&dir).map_err(|error| {
                format!("failed to create {}: {error}", dir.display())
            })?;
            created.push((*rel).to_string());
        }
    }
    Ok((root, existed, created))
}

pub fn instances_dir() -> Result<PathBuf, String> {
    Ok(data_root()?.join("instances"))
}

pub fn shared_dir() -> Result<PathBuf, String> {
    Ok(data_root()?.join("shared"))
}

pub fn java_dir() -> Result<PathBuf, String> {
    Ok(shared_dir()?.join("java"))
}

pub fn config_file() -> Result<PathBuf, String> {
    Ok(data_root()?.join("config.json"))
}
