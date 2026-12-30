//! Minecraft world scanning for the "My Worlds" section.
//!
//! Worlds live in `<data>/instances/<id>/<game_dir>/saves/<world>/`. Every
//! metric reported here is measured by actually walking the world folder —
//! sizes, file counts and timestamps come from the filesystem, play time
//! comes from Minecraft's own `stats/*.json` (`minecraft:play_time`, which
//! is stored in ticks and converted to seconds here). Nothing is estimated.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::instances::{GameType, InstanceStore};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WorldSize {
    pub total_bytes: u64,
    pub region_bytes: u64,
    pub playerdata_bytes: u64,
    pub data_bytes: u64,
    pub nether_bytes: u64,
    pub end_bytes: u64,
    pub other_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorldInfo {
    pub instance_id: String,
    pub profile_name: String,
    pub game_type: GameType,
    pub minecraft_version: Option<String>,
    pub loader_type: Option<String>,
    /// Folder name inside saves/ — the id used by all world commands.
    pub world: String,
    /// Display name (folder name or user override from world_names.json).
    pub display_name: String,
    pub path: String,
    pub size: WorldSize,
    pub file_count: u64,
    pub region_count: u64,
    pub dimension_count: u64,
    pub created_at: Option<String>,
    /// level.dat modification time — last world save.
    pub last_saved_at: Option<String>,
    /// Summed `minecraft:play_time` across stats/*.json, in seconds.
    /// `None` when no stats file exists.
    pub play_time_seconds: Option<u64>,
    /// Folder name of a currently running game that uses this world is
    /// unknown to the launcher; callers check game status separately.
    pub has_icon: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldBackup {
    pub instance_id: String,
    pub world: String,
    pub file_name: String,
    pub path: String,
    pub size_bytes: u64,
    pub created_at: String,
}

// ---------------------------------------------------------------------------
// Display-name overrides
// ---------------------------------------------------------------------------

fn names_path(data_root: &Path) -> PathBuf {
    data_root.join("stats").join("world_names.json")
}

fn load_names(data_root: &Path) -> HashMap<String, String> {
    fs::read(names_path(data_root))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn save_names(data_root: &Path, names: &HashMap<String, String>) -> Result<(), String> {
    let path = names_path(data_root);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create stats dir: {e}"))?;
    }
    let bytes = serde_json::to_vec_pretty(names).map_err(|e| e.to_string())?;
    fs::write(&path, bytes).map_err(|e| format!("write {}: {e}", path.display()))
}

fn name_key(instance_id: &str, world: &str) -> String {
    format!("{instance_id}/{world}")
}

pub fn rename_world_display(
    data_root: &Path,
    instance_id: &str,
    world: &str,
    new_name: &str,
) -> Result<String, String> {
    let trimmed = new_name.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err("world name must be 1-64 characters".to_string());
    }
    if trimmed.chars().any(|c| matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')) {
        return Err("world name contains forbidden characters".to_string());
    }
    let mut names = load_names(data_root);
    names.insert(name_key(instance_id, world), trimmed.to_string());
    save_names(data_root, &names)?;
    Ok(trimmed.to_string())
}

// ---------------------------------------------------------------------------
// World discovery + measurement
// ---------------------------------------------------------------------------

fn rfc3339_of(meta: &fs::Metadata, modified: bool) -> Option<String> {
    let time = if modified {
        meta.modified().ok()?
    } else {
        meta.created().ok()?
    };
    let dt: chrono::DateTime<chrono::Utc> = time.into();
    Some(dt.to_rfc3339())
}

fn dir_size(path: &Path) -> (u64, u64) {
    let mut bytes = 0u64;
    let mut files = 0u64;
    for entry in walkdir::WalkDir::new(path)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if !entry.file_type().is_file() {
            continue;
        }
        files += 1;
        bytes += entry.metadata().map(|m| m.len()).unwrap_or(0);
    }
    (bytes, files)
}

fn classify(name: &str) -> &'static str {
    match name {
        "region" => "region",
        "playerdata" => "playerdata",
        "data" => "data",
        "DIM-1" => "nether",
        "DIM1" => "end",
        _ => "other",
    }
}

/// Reads `minecraft:play_time` (ticks) from every stats/*.json in the world.
fn play_time_seconds(world_dir: &Path) -> Option<u64> {
    let stats_dir = world_dir.join("stats");
    let entries = fs::read_dir(&stats_dir).ok()?;
    let mut total_ticks = 0u64;
    let mut found = false;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else { continue };
        let Ok(json) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
            continue;
        };
        // stats.<uuid>.json → stats."minecraft:custom"."minecraft:play_time"
        // (ticks). Older/alternate layouts may nest differently; check both.
        let ticks = json
            .pointer("/stats/minecraft:custom/minecraft:play_time")
            .or_else(|| json.pointer("/stats/minecraft:play_time"))
            .and_then(|v| v.as_u64());
        if let Some(t) = ticks {
            found = true;
            total_ticks += t;
        }
    }
    found.then_some(total_ticks / 20)
}

fn scan_world(
    instance: &crate::instances::Instance,
    world_dir: &Path,
    display_names: &HashMap<String, String>,
) -> Option<WorldInfo> {
    let level_dat = world_dir.join("level.dat");
    if !level_dat.is_file() {
        return None;
    }
    let world_name = world_dir.file_name()?.to_str()?.to_string();

    let mut size = WorldSize::default();
    let mut file_count = 0u64;
    let mut region_count = 0u64;
    let mut dimension_count = 0u64;

    // Top-level buckets
    let mut buckets: HashMap<&'static str, (u64, u64)> = HashMap::new();
    if let Ok(entries) = fs::read_dir(world_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let (bytes, files) = dir_size(&path);
                file_count += files;
                let cname = entry.file_name().to_string_lossy().to_string();
                let kind = classify(&cname);
                *buckets.entry(kind).or_default() = (bytes, files);
                if matches!(kind, "nether" | "end") {
                    dimension_count += 1;
                }
            } else if path.is_file() {
                file_count += 1;
                let len = path.metadata().map(|m| m.len()).unwrap_or(0);
                *buckets.entry("other").or_default() =
                    (buckets.get("other").map(|b| b.0).unwrap_or(0) + len, buckets.get("other").map(|b| b.1).unwrap_or(0) + 1);
            }
        }
    }
    // region/*.mca count
    let region_dir = world_dir.join("region");
    if let Ok(entries) = fs::read_dir(&region_dir) {
        region_count = entries
            .flatten()
            .filter(|e| {
                e.path()
                    .extension()
                    .and_then(|x| x.to_str())
                    .map(|x| x.eq_ignore_ascii_case("mca"))
                    .unwrap_or(false)
            })
            .count() as u64;
    }

    for (key, (bytes, _)) in buckets {
        match key {
            "region" => size.region_bytes = bytes,
            "playerdata" => size.playerdata_bytes = bytes,
            "data" => size.data_bytes = bytes,
            "nether" => size.nether_bytes = bytes,
            "end" => size.end_bytes = bytes,
            _ => size.other_bytes += bytes,
        }
    }
    size.total_bytes = size.region_bytes
        + size.playerdata_bytes
        + size.data_bytes
        + size.nether_bytes
        + size.end_bytes
        + size.other_bytes;

    let meta = fs::metadata(&level_dat).ok()?;
    let created_at = rfc3339_of(&meta, false);
    let last_saved_at = rfc3339_of(&meta, true);
    let play_time_seconds = play_time_seconds(world_dir);
    let has_icon = world_dir.join("icon.png").is_file();
    let display = display_names
        .get(&name_key(&instance.id, &world_name))
        .cloned()
        .unwrap_or_else(|| world_name.clone());

    Some(WorldInfo {
        instance_id: instance.id.clone(),
        profile_name: instance.name.clone(),
        game_type: instance.game_type.clone(),
        minecraft_version: instance.minecraft_version.clone(),
        loader_type: instance.loader_type.map(|l| format!("{l:?}").to_lowercase()),
        world: world_name,
        display_name: display,
        path: world_dir.display().to_string(),
        size,
        file_count,
        region_count,
        dimension_count,
        created_at,
        last_saved_at,
        play_time_seconds,
        has_icon,
    })
}

/// Lists every world across all Minecraft Original instances (or a single
/// instance when `instance_id` is given).
pub fn list_worlds(data_root: &Path, instance_id: Option<&str>) -> Result<Vec<WorldInfo>, String> {
    let store = InstanceStore::new(data_root.join("instances"));
    let instances = store.list()?;
    let names = load_names(data_root);
    let mut out = Vec::new();

    for instance in instances {
        if instance.game_type != GameType::MinecraftOriginal {
            continue;
        }
        if let Some(want) = instance_id {
            if instance.id != want {
                continue;
            }
        }
        let game_dir = instance.game_directory.clone();
        let saves = data_root
            .join("instances")
            .join(&instance.id)
            .join(&game_dir)
            .join("saves");
        let Ok(entries) = fs::read_dir(&saves) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if let Some(info) = scan_world(&instance, &path, &names) {
                    out.push(info);
                }
            }
        }
    }
    out.sort_by(|a, b| {
        b.last_saved_at
            .cmp(&a.last_saved_at)
            .then(a.display_name.cmp(&b.display_name))
    });
    Ok(out)
}

/// Resolves `<data>/instances/<id>/<game_dir>/saves/<world>` with traversal
/// protection. `world` may be the folder name or the display name.
pub fn world_dir_for(
    data_root: &Path,
    instance_id: &str,
    world: &str,
) -> Result<PathBuf, String> {
    if world.is_empty() || world.contains('/') || world.contains('\\') || world.contains("..") {
        return Err("invalid world name".to_string());
    }
    let store = InstanceStore::new(data_root.join("instances"));
    let instance = store.get(instance_id)?;
    if instance.game_type != GameType::MinecraftOriginal {
        return Err("worlds are only available for Minecraft Original instances".to_string());
    }
    let dir = data_root
        .join("instances")
        .join(instance_id)
        .join(&instance.game_directory)
        .join("saves")
        .join(world);
    if !dir.join("level.dat").is_file() {
        return Err(format!("world '{world}' not found in saves/"));
    }
    Ok(dir)
}

/// Returns the world's `icon.png` as a `data:image/png;base64,...` URL.
pub fn world_cover(data_root: &Path, instance_id: &str, world: &str) -> Result<Option<String>, String> {
    let dir = world_dir_for(data_root, instance_id, world)?;
    let icon = dir.join("icon.png");
    if !icon.is_file() {
        return Ok(None);
    }
    let bytes = fs::read(&icon).map_err(|e| format!("read icon: {e}"))?;
    Ok(Some(format!(
        "data:image/png;base64,{}",
        base64_encode(&bytes)
    )))
}

pub(crate) fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { TABLE[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[n as usize & 63] as char } else { '=' });
    }
    out
}

/// Deletes a world folder. The caller is responsible for the running-game
/// guard and for creating an automatic backup first.
pub fn delete_world_dir(data_root: &Path, instance_id: &str, world: &str) -> Result<(), String> {
    let dir = world_dir_for(data_root, instance_id, world)?;
    fs::remove_dir_all(&dir).map_err(|e| format!("delete {}: {e}", dir.display()))
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWorldInput {
    pub instance_id: String,
    pub name: String,
    pub seed: Option<String>,
    pub game_mode: String, // "survival", "creative", "adventure", "spectator"
    pub difficulty: String, // "peaceful", "easy", "normal", "hard"
    pub enable_cheats: bool,
    pub generate_structures: bool,
}

// ---------------------------------------------------------------------------
// Minimal NBT serializer for level.dat generation
// ---------------------------------------------------------------------------

/// NBT tag payload. Only the subset needed for a level.dat is implemented.
enum Nbt {
    Byte(i8),
    Int(i32),
    Long(i64),
    Float(f32),
    Str(String),
    Compound(Vec<(String, Nbt)>),
}

impl Nbt {
    fn tag_id(&self) -> u8 {
        match self {
            Nbt::Byte(_) => 1,
            Nbt::Int(_) => 3,
            Nbt::Long(_) => 4,
            Nbt::Float(_) => 5,
            Nbt::Str(_) => 8,
            Nbt::Compound(_) => 10,
        }
    }

    fn write_payload(&self, out: &mut Vec<u8>) {
        match self {
            Nbt::Byte(v) => out.push(*v as u8),
            Nbt::Int(v) => out.extend_from_slice(&v.to_be_bytes()),
            Nbt::Long(v) => out.extend_from_slice(&v.to_be_bytes()),
            Nbt::Float(v) => out.extend_from_slice(&v.to_be_bytes()),
            Nbt::Str(s) => {
                let bytes = s.as_bytes();
                out.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
                out.extend_from_slice(bytes);
            }
            Nbt::Compound(entries) => {
                for (name, tag) in entries {
                    out.push(tag.tag_id());
                    let name_bytes = name.as_bytes();
                    out.extend_from_slice(&(name_bytes.len() as u16).to_be_bytes());
                    out.extend_from_slice(name_bytes);
                    tag.write_payload(out);
                }
                out.push(0); // TAG_End
            }
        }
    }
}

/// Serializes a root compound (with empty name) into raw NBT bytes.
fn nbt_root(root: Nbt) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(10); // TAG_Compound
    out.extend_from_slice(&0u16.to_be_bytes()); // empty root name
    root.write_payload(&mut out);
    out
}

fn compound(entries: Vec<(&str, Nbt)>) -> Nbt {
    Nbt::Compound(entries.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

fn byte(v: bool) -> Nbt {
    Nbt::Byte(if v { 1 } else { 0 })
}

/// Maps a Minecraft version string to its data version (best effort).
fn data_version_for(mc_version: &str) -> i32 {
    match mc_version {
        v if v.starts_with("1.21.4") => 4189,
        v if v.starts_with("1.21.2") || v.starts_with("1.21.3") => 4080,
        v if v == "1.21.1" => 3955,
        v if v == "1.21" => 3953,
        v if v.starts_with("1.20.5") || v.starts_with("1.20.6") => 3837,
        v if v.starts_with("1.20.3") || v.starts_with("1.20.4") => 3700,
        v if v.starts_with("1.20.2") => 3578,
        v if v.starts_with("1.20") => 3465,
        v if v.starts_with("1.19.4") => 3337,
        v if v.starts_with("1.19.3") => 3218,
        v if v.starts_with("1.19") => 3120,
        v if v.starts_with("1.18") => 2865,
        _ => 3955, // default to 1.21.x
    }
}

/// Builds the gzip-compressed NBT bytes for a valid `level.dat` with the
/// requested world settings. Dimensions reference vanilla presets, so
/// Minecraft fills in the full generation parameters on first load.
fn build_level_dat(
    world_name: &str,
    mc_version: &str,
    seed: i64,
    input: &CreateWorldInput,
) -> Result<Vec<u8>, String> {
    let game_type: i32 = match input.game_mode.as_str() {
        "creative" => 1,
        "adventure" => 2,
        "spectator" => 3,
        _ => 0,
    };
    let difficulty: i8 = match input.difficulty.as_str() {
        "peaceful" => 0,
        "easy" => 1,
        "hard" => 3,
        _ => 2,
    };
    let data_version = data_version_for(mc_version);
    let now_millis: i64 = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);

    let noise_dimension = |dim_type: &str, preset: &str, biome: Nbt| {
        compound(vec![
            ("type", Nbt::Str(dim_type.to_string())),
            (
                "generator",
                compound(vec![
                    ("type", Nbt::Str("minecraft:noise".to_string())),
                    ("biome_source", biome),
                    ("settings", Nbt::Str(preset.to_string())),
                ]),
            ),
        ])
    };
    let multi_noise = |preset: &str| {
        compound(vec![
            ("type", Nbt::Str("minecraft:multi_noise".to_string())),
            ("preset", Nbt::Str(preset.to_string())),
        ])
    };

    let dimensions = compound(vec![
        (
            "minecraft:overworld",
            noise_dimension("minecraft:overworld", "minecraft:overworld", multi_noise("minecraft:overworld")),
        ),
        (
            "minecraft:the_nether",
            noise_dimension("minecraft:the_nether", "minecraft:nether", multi_noise("minecraft:nether")),
        ),
        (
            "minecraft:the_end",
            noise_dimension(
                "minecraft:the_end",
                "minecraft:end",
                compound(vec![("type", Nbt::Str("minecraft:the_end".to_string()))]),
            ),
        ),
    ]);

    let world_gen_settings = compound(vec![
        ("bonus_chest", byte(false)),
        ("generate_features", byte(input.generate_structures)),
        ("seed", Nbt::Long(seed)),
        ("dimensions", dimensions),
    ]);

    let version = compound(vec![
        ("Id", Nbt::Int(data_version)),
        ("Name", Nbt::Str(mc_version.to_string())),
        ("Series", Nbt::Str("main".to_string())),
        ("Snapshot", byte(false)),
    ]);

    let data = compound(vec![
        ("allowCommands", byte(input.enable_cheats)),
        ("bonus_chest", byte(false)),
        ("clearWeatherTime", Nbt::Int(0)),
        ("DataVersion", Nbt::Int(data_version)),
        ("DayTime", Nbt::Long(0)),
        ("Difficulty", Nbt::Byte(difficulty)),
        ("DifficultyLocked", byte(false)),
        ("GameType", Nbt::Int(game_type)),
        ("hardcore", byte(false)),
        ("initialized", byte(true)),
        ("LastPlayed", Nbt::Long(now_millis)),
        ("LevelName", Nbt::Str(world_name.to_string())),
        ("raining", byte(false)),
        ("rainTime", Nbt::Int(100_000)),
        ("SpawnAngle", Nbt::Float(0.0)),
        ("SpawnX", Nbt::Int(0)),
        ("SpawnY", Nbt::Int(64)),
        ("SpawnZ", Nbt::Int(0)),
        ("thundering", byte(false)),
        ("thunderTime", Nbt::Int(100_000)),
        ("Time", Nbt::Long(0)),
        ("version", Nbt::Int(19133)),
        ("Version", version),
        ("WorldGenSettings", world_gen_settings),
    ]);

    let root = compound(vec![("Data", data)]);
    let raw = nbt_root(root);

    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::Write;
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(&raw)
        .map_err(|e| format!("gzip level.dat: {e}"))?;
    encoder.finish().map_err(|e| format!("gzip level.dat: {e}"))
}

/// Creates a new Minecraft world from the launcher. This generates a minimal
/// level.dat file with the specified settings. The world will be fully generated
/// when the player first enters it in Minecraft.
pub fn create_world(data_root: &Path, input: CreateWorldInput) -> Result<WorldInfo, String> {
    let store = InstanceStore::new(data_root.join("instances"));
    let instance = store.get(&input.instance_id)?;
    if instance.game_type != GameType::MinecraftOriginal {
        return Err("worlds are only available for Minecraft Original instances".to_string());
    }

    // Validate world name
    let world_name = input.name.trim();
    if world_name.is_empty() || world_name.len() > 64 {
        return Err("world name must be 1-64 characters".to_string());
    }
    if world_name.chars().any(|c| matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')) {
        return Err("world name contains forbidden characters".to_string());
    }

    // Create world directory
    let saves_dir = data_root
        .join("instances")
        .join(&instance.id)
        .join(&instance.game_directory)
        .join("saves");
    fs::create_dir_all(&saves_dir)
        .map_err(|e| format!("failed to create saves directory: {e}"))?;

    let world_dir = saves_dir.join(&world_name);
    if world_dir.exists() {
        return Err("world with this name already exists".to_string());
    }
    fs::create_dir_all(&world_dir)
        .map_err(|e| format!("failed to create world directory: {e}"))?;

    // Create required subdirectories
    fs::create_dir_all(world_dir.join("region"))
        .map_err(|e| format!("failed to create region directory: {e}"))?;
    fs::create_dir_all(world_dir.join("playerdata"))
        .map_err(|e| format!("failed to create playerdata directory: {e}"))?;
    fs::create_dir_all(world_dir.join("data"))
        .map_err(|e| format!("failed to create data directory: {e}"))?;

    // Generate a valid NBT level.dat (gzip-compressed) so Minecraft can open
    // the world directly from the single-player list.
    let seed: i64 = input.seed.as_ref().and_then(|s| s.parse().ok()).unwrap_or_else(|| {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos() as i64
    });

    let mc_version = instance.minecraft_version.as_deref().unwrap_or("1.21.1");
    let level_bytes = build_level_dat(&world_name, mc_version, seed, &input)?;
    fs::write(world_dir.join("level.dat"), level_bytes)
        .map_err(|e| format!("failed to write level.dat: {e}"))?;

    // session.lock content is opaque to the launcher — Minecraft rewrites it.
    fs::write(world_dir.join("session.lock"), format!("{}", seed))
        .map_err(|e| format!("failed to write session.lock: {e}"))?;

    // Scan the created world
    let names = load_names(data_root);
    let world_info = scan_world(&instance, &world_dir, &names)
        .ok_or_else(|| "failed to scan created world".to_string())?;

    Ok(world_info)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instances::{CreateInstanceInput, GameType, InstanceStore};

    fn fixture() -> (PathBuf, String) {
        let root = std::env::temp_dir().join(format!("nc-worlds-{}", uuid::Uuid::new_v4()));
        let store = InstanceStore::new(root.join("instances"));
        let instance = store
            .create(CreateInstanceInput {
                name: "Test".to_string(),
                game_type: GameType::MinecraftOriginal,
                minecraft_version: Some("1.21.1".to_string()),
                loader_type: Some(crate::instances::LoaderType::Vanilla),
                loader_version: None,
            })
            .unwrap();
        let saves = root
            .join("instances")
            .join(&instance.id)
            .join(&instance.game_directory)
            .join("saves")
            .join("TestWorld");
        fs::create_dir_all(saves.join("region")).unwrap();
        fs::create_dir_all(saves.join("playerdata")).unwrap();
        fs::write(saves.join("level.dat"), b"fake-nbt").unwrap();
        fs::write(saves.join("region").join("r.0.0.mca"), vec![0u8; 1024]).unwrap();
        fs::write(saves.join("playerdata").join("p.dat"), vec![0u8; 512]).unwrap();
        (root, instance.id)
    }

    #[test]
    fn builds_valid_level_dat() {
        let input = CreateWorldInput {
            instance_id: "x".to_string(),
            name: "Test".to_string(),
            seed: Some("42".to_string()),
            game_mode: "survival".to_string(),
            difficulty: "normal".to_string(),
            enable_cheats: true,
            generate_structures: true,
        };
        let bytes = build_level_dat("Test", "1.21.1", 42, &input).unwrap();
        // gzip magic
        assert_eq!(&bytes[..2], &[0x1f, 0x8b]);
        // decompress and check NBT root
        use flate2::read::GzDecoder;
        use std::io::Read;
        let mut dec = GzDecoder::new(&bytes[..]);
        let mut raw = Vec::new();
        dec.read_to_end(&mut raw).unwrap();
        assert_eq!(raw[0], 10); // TAG_Compound root
        let text = String::from_utf8_lossy(&raw);
        assert!(text.contains("Data"));
        assert!(text.contains("LevelName"));
        assert!(text.contains("Test"));
        assert!(text.contains("WorldGenSettings"));
        assert!(text.contains("minecraft:overworld"));
        assert!(text.contains("minecraft:the_nether"));
        assert!(text.contains("minecraft:the_end"));
    }

    #[test]
    fn lists_and_measures_world() {
        let (root, id) = fixture();
        let worlds = list_worlds(&root, None).unwrap();
        assert_eq!(worlds.len(), 1);
        let w = &worlds[0];
        assert_eq!(w.world, "TestWorld");
        assert_eq!(w.instance_id, id);
        assert_eq!(w.size.total_bytes, 1544);
        assert_eq!(w.region_count, 1);
        assert_eq!(w.file_count, 3); // level.dat + region file + playerdata file
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rename_display_name() {
        let (root, id) = fixture();
        rename_world_display(&root, &id, "TestWorld", "Мой мир").unwrap();
        let worlds = list_worlds(&root, Some(&id)).unwrap();
        assert_eq!(worlds[0].display_name, "Мой мир");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_traversal() {
        let (root, id) = fixture();
        assert!(world_dir_for(&root, &id, "../escape").is_err());
        assert!(world_dir_for(&root, &id, "NoSuch").is_err());
        let _ = fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod real_data_tests {
    use super::*;
    use crate::{backups, sessions};

    /// Manual smoke test against the real portable data dir:
    ///   NEXTCRAFT_DATA_DIR=<abs path> cargo test real_data -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_data_smoke() {
        let Ok(root) = std::env::var("NEXTCRAFT_DATA_DIR").map(PathBuf::from) else {
            eprintln!("NEXTCRAFT_DATA_DIR not set — skipping");
            return;
        };
        let worlds = list_worlds(&root, None).unwrap();
        eprintln!("worlds found: {}", worlds.len());
        for w in &worlds {
            eprintln!(
                "  {} | {} | {:.1} MB | files={} regions={} dims={} | play={:?}s",
                w.world,
                w.profile_name,
                w.size.total_bytes as f64 / 1_048_576.0,
                w.file_count,
                w.region_count,
                w.dimension_count,
                w.play_time_seconds,
            );
        }
        assert!(!worlds.is_empty(), "expected at least one real world");

        let stats = sessions::collect_stats(&root).unwrap();
        eprintln!(
            "sessions: {} total, {}s play, {} running, {} interrupted",
            stats.total_sessions, stats.total_play_seconds, stats.running_sessions, stats.interrupted_sessions
        );

        let w = &worlds[0];
        let backup = backups::create_backup(&root, &w.instance_id, &w.world).unwrap();
        eprintln!(
            "backup: {} ({} bytes)",
            backup.file_name,
            backup.size_bytes
        );
        let list = backups::list_backups(&root, &w.instance_id, &w.world).unwrap();
        assert!(!list.is_empty());
    }
}
