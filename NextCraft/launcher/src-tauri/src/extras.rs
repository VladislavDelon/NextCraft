//! Missing mod libraries, Modrinth resource packs and the in-game skin.

use crate::modrinth::{self, ModrinthVersion};
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use ureq::Agent;

const API: &str = "https://api.modrinth.com/v2";
const SKIN_PACK: &str = "nextcraft_skin.zip";

/// A jar in the mods folder that Modrinth recognises by its hash.
pub struct InstalledProject {
    pub file_name: String,
    pub version_id: String,
    pub dependencies: Vec<(String, String)>, // (project_id, dependency_type)
}

pub fn agent(timeout_secs: u64) -> Agent {
    ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(timeout_secs))
        .build()
}

/// Maps Modrinth project id -> the enabled jar that provides it.
pub fn installed_projects(agent: &Agent, mods_dir: &Path) -> Result<HashMap<String, InstalledProject>, String> {
    projects_in(agent, mods_dir, false)
}

fn projects_in(agent: &Agent, mods_dir: &Path, with_disabled: bool) -> Result<HashMap<String, InstalledProject>, String> {
    let mut files = HashMap::new();
    for entry in fs::read_dir(mods_dir).into_iter().flatten().flatten() {
        let path = entry.path();
        let disabled = with_disabled && path.to_string_lossy().ends_with(".jar.disabled");
        if disabled || path.extension().is_some_and(|e| e == "jar") {
            let bytes = fs::read(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
            let hash: String = Sha1::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
            files.insert(hash, entry.file_name().to_string_lossy().into_owned());
        }
    }
    if files.is_empty() {
        return Ok(HashMap::new());
    }
    let known: Value = agent
        .post(&format!("{API}/version_files"))
        .set("User-Agent", crate::download::USER_AGENT)
        .send_json(json!({ "hashes": files.keys().collect::<Vec<_>>(), "algorithm": "sha1" }))
        .map_err(|e| format!("Modrinth request failed: {e}"))?
        .into_json()
        .map_err(|e| format!("failed to parse Modrinth response: {e}"))?;

    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_string);
    let found = files
        .into_iter()
        .filter_map(|(hash, file_name)| {
            let version = known.get(&hash)?;
            let dependencies = version["dependencies"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|d| Some((text(d, "project_id")?, text(d, "dependency_type")?)))
                .collect();
            let version_id = text(version, "id")?;
            Some((text(version, "project_id")?, InstalledProject { file_name, version_id, dependencies }))
        })
;
    let mut projects: HashMap<String, InstalledProject> = HashMap::new();
    for (id, project) in found {
        // An enabled copy wins over a disabled one.
        if !projects.contains_key(&id) || !project.file_name.ends_with(".disabled") {
            projects.insert(id, project);
        }
    }
    Ok(projects)
}

/// Downloads the primary file of a version, verifying its hash.
fn download_version(agent: &Agent, version: &ModrinthVersion, dir: &Path) -> Result<String, String> {
    let file = crate::mods::primary_file(version).ok_or("version has no files")?;
    let name = Path::new(&file.filename).file_name().and_then(|n| n.to_str());
    if name != Some(file.filename.as_str()) || !modrinth::is_allowed_download_url(&file.url) {
        return Err(format!("unsafe download: {}", file.filename));
    }
    let sha1 = file.hashes.as_ref().and_then(|h| h.sha1.as_deref()).ok_or("file has no sha1")?;
    fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    crate::download::download_to_path(
        agent,
        &file.url,
        &dir.join(&file.filename),
        sha1,
        file.size.unwrap_or(0),
        &AtomicBool::new(false),
        &|_| {},
    )?;
    Ok(file.filename.clone())
}

/// Older launcher builds also downloaded `-sources.jar` next to the mod,
/// which the game then loads as a duplicate.
fn remove_source_jars(mods_dir: &Path) {
    for entry in fs::read_dir(mods_dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(stem) = name.strip_suffix("-sources.jar") {
            if mods_dir.join(format!("{stem}.jar")).is_file() {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

/// Mods that replace each other and crash or misbehave when combined.
const RIVALS: [&[&str]; 3] = [
    &["sodium", "embeddium", "rubidium"],
    &["iris", "oculus"],
    &["lithium", "canary", "radium"],
];

/// Reasons why adding `version` to the installed mods may break the game,
/// based on what authors declare on Modrinth and a short list of rivals.
/// `titles` maps installed file names to display names.
pub fn find_conflicts(
    agent: &Agent,
    mods_dir: &Path,
    project_id: &str,
    version: &ModrinthVersion,
    local_mod_ids: &[String],
    titles: &HashMap<String, String>,
) -> Result<Vec<String>, String> {
    let installed = installed_projects(agent, mods_dir)?;
    let title = |p: &InstalledProject| titles.get(&p.file_name).unwrap_or(&p.file_name).clone();
    let mut found = Vec::new();
    for dep in &version.dependencies {
        let Some(other) = dep.project_id.as_ref().and_then(|id| installed.get(id)) else {
            continue;
        };
        if dep.dependency_type == "incompatible" {
            found.push(format!("автор мода указал несовместимость с «{}»", title(other)));
        } else if dep.dependency_type == "required"
            && dep.version_id.as_ref().is_some_and(|v| *v != other.version_id)
        {
            found.push(format!("мод проверен с другой версией «{}», чем стоит у вас", title(other)));
        }
    }
    for (id, other) in &installed {
        let rejects = other.dependencies.iter().any(|(p, kind)| p == project_id && kind == "incompatible");
        if id != project_id && rejects {
            found.push(format!("«{}» указан как несовместимый с этим модом", title(other)));
        }
    }
    let slug = normalize(&modrinth::get_project(agent, project_id)?.slug);
    let local: Vec<String> = local_mod_ids.iter().map(|id| normalize(id)).collect();
    for group in RIVALS.iter().filter(|g| g.contains(&slug.as_str())) {
        for rival in group.iter().filter(|r| **r != slug && local.iter().any(|l| l == *r)) {
            found.push(format!("у вас уже стоит «{rival}», он делает то же самое"));
        }
    }
    found.sort();
    found.dedup();
    Ok(found)
}

/// File name -> Modrinth categories of every recognised installed mod.
pub fn installed_categories(agent: &Agent, mods_dir: &Path) -> Result<HashMap<String, Vec<String>>, String> {
    let installed = installed_projects(agent, mods_dir)?;
    if installed.is_empty() {
        return Ok(HashMap::new());
    }
    let ids = json!(installed.keys().collect::<Vec<_>>()).to_string();
    let projects: Vec<Value> = agent
        .get(&format!("{API}/projects"))
        .query("ids", &ids)
        .set("User-Agent", crate::download::USER_AGENT)
        .call()
        .map_err(|e| format!("Modrinth request failed: {e}"))?
        .into_json()
        .map_err(|e| format!("failed to parse Modrinth response: {e}"))?;
    Ok(projects
        .iter()
        .filter_map(|p| {
            let file = installed.get(p["id"].as_str()?)?.file_name.clone();
            let categories = p["categories"].as_array()?.iter().filter_map(Value::as_str).map(str::to_string).collect();
            Some((file, categories))
        })
        .collect())
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledState {
    /// `None` when Modrinth does not recognise the installed file.
    pub version_id: Option<String>,
    pub enabled: bool,
}

/// Whether a project is already in the mods folder, enabled or not.
/// `local` holds (mod id, enabled) read from the jars themselves and covers
/// files from other sources or a missing connection.
pub fn find_installed(
    agent: &Agent,
    mods_dir: &Path,
    project_id: &str,
    slug: &str,
    local: &[(String, bool)],
) -> Option<InstalledState> {
    if let Some(found) = projects_in(agent, mods_dir, true).ok().and_then(|mut p| p.remove(project_id)) {
        let enabled = !found.file_name.ends_with(".disabled");
        return Some(InstalledState { version_id: Some(found.version_id), enabled });
    }
    let slug = normalize(slug);
    local
        .iter()
        .filter(|(id, _)| normalize(id) == slug)
        .map(|(_, enabled)| *enabled)
        .max()
        .map(|enabled| InstalledState { version_id: None, enabled })
}

fn normalize(id: &str) -> String {
    id.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase()
}

/// Installs the required libraries that installed mods declare on Modrinth
/// but that are not in the folder yet. Optional dependencies are left alone.
/// `local_mod_ids` protects jars Modrinth does not know from being duplicated.
pub fn repair_dependencies(
    agent: &Agent,
    mods_dir: &Path,
    mc_version: &str,
    loader: &str,
    local_mod_ids: &[String],
) -> Result<Vec<(String, ModrinthVersion, String)>, String> {
    remove_source_jars(mods_dir);
    let installed = installed_projects(agent, mods_dir)?;
    let required = |deps: &[(String, String)]| -> Vec<String> {
        deps.iter().filter(|(_, kind)| kind == "required").map(|(id, _)| id.clone()).collect()
    };
    let mut queue: Vec<String> = installed.values().flat_map(|p| required(&p.dependencies)).collect();
    let mut seen: std::collections::HashSet<String> = installed.keys().cloned().collect();
    let local: Vec<String> = local_mod_ids.iter().map(|id| normalize(id)).collect();
    let mut added = Vec::new();
    while let Some(project_id) = queue.pop() {
        if !seen.insert(project_id.clone()) {
            continue;
        }
        let project = modrinth::get_project(agent, &project_id)?;
        if local.contains(&normalize(&project.slug)) {
            continue;
        }
        let version = modrinth::latest_compatible_version(agent, &project_id, mc_version, loader)?
            .ok_or_else(|| format!("нет версии «{}» под Minecraft {mc_version} / {loader}", project.title))?;
        let file_name = download_version(agent, &version, mods_dir)?;
        queue.extend(
            version
                .dependencies
                .iter()
                .filter(|d| d.dependency_type == "required")
                .filter_map(|d| d.project_id.clone()),
        );
        added.push((file_name, version, project_id));
    }
    Ok(added)
}

pub fn install_pack(
    agent: &Agent,
    dir: &Path,
    project_id: &str,
    mc_version: &str,
    loader: &str,
) -> Result<String, String> {
    let version = modrinth::latest_compatible_version(agent, project_id, mc_version, loader)?
        .ok_or_else(|| format!("нет версии под Minecraft {mc_version}"))?;
    download_version(agent, &version, dir)
}

pub fn skin_path(user_root: &Path) -> PathBuf {
    user_root.join("skin.png")
}

pub fn cape_path(user_root: &Path) -> PathBuf {
    user_root.join("cape.png")
}

fn cape_entitlement_path(user_root: &Path) -> PathBuf {
    user_root.join("cape-unlocked.flag")
}

/// The cape feature is a paid extra: the flag is dropped by the shop once the
/// account owns it. Capes can be tried on freely; the game only gets one when
/// the flag exists.
pub fn cape_unlocked(user_root: &Path) -> bool {
    cape_entitlement_path(user_root).is_file()
}

pub fn unlock_cape_feature(user_root: &Path) -> std::io::Result<()> {
    fs::write(cape_entitlement_path(user_root), b"on")
}

/// Copies the user's cape PNG next to the game as `nextcraft-cape.png` — the
/// skin-model mod registers it as the player's cape texture at startup.
/// Removes the file when no cape is chosen or the feature is not owned.
pub fn apply_cape(game_dir: &Path, user_root: &Path) -> Result<(), String> {
    let target = game_dir.join("nextcraft-cape.png");
    if !cape_unlocked(user_root) {
        let _ = fs::remove_file(&target);
        return Ok(());
    }
    match fs::read(cape_path(user_root)) {
        Ok(png) if !png.is_empty() => {
            fs::write(&target, png).map_err(|e| format!("cape file: {e}"))
        }
        _ => {
            let _ = fs::remove_file(&target);
            Ok(())
        }
    }
}

/// Writes the chosen skin model for the NextCraft skin-model mod, which reads
/// `nextcraft-skin-model.txt` in the game directory at startup.
pub fn apply_skin_model(game_dir: &Path, user_root: &Path) -> Result<(), String> {
    let file = game_dir.join("nextcraft-skin-model.txt");
    fs::write(&file, crate::users::skin_model_of(user_root))
        .map_err(|e| format!("skin model file: {e}"))
}

/// The bundled NeoForge mod that applies the Alex (slim) arm model in game.
/// Built by `gradlew :skinmodel:build` (compatibility/skinmodel) and copied here.
const SKIN_MOD_JAR: &[u8] = include_bytes!("../resources/nextcraft-skin-model.jar");

/// Drops the bundled skin-model mod into the instance's mods directory.
/// Only useful (and only called) for NeoForge instances.
pub fn apply_skin_mod(game_dir: &Path) -> Result<(), String> {
    let dir = game_dir.join("mods");
    fs::create_dir_all(&dir).map_err(|e| format!("mods dir: {e}"))?;
    fs::write(dir.join("NextCraftSkinModel.jar"), SKIN_MOD_JAR)
        .map_err(|e| format!("skin mod jar: {e}"))
}

/// Shows the user's skin in game without any mod: a resource pack replaces the
/// default player textures (used by offline sessions) and is enabled in
/// `options.txt`. Removes the pack when no skin is chosen.
pub fn apply_skin(game_dir: &Path, user_root: &Path) -> Result<(), String> {
    let pack = game_dir.join("resourcepacks").join(SKIN_PACK);
    let Ok(skin) = fs::read(skin_path(user_root)) else {
        let _ = fs::remove_file(pack);
        return Ok(());
    };
    let io = |e: std::io::Error| format!("skin pack: {e}");
    fs::create_dir_all(game_dir.join("resourcepacks")).map_err(io)?;
    let mut zip = zip::ZipWriter::new(fs::File::create(&pack).map_err(io)?);
    let options = zip::write::SimpleFileOptions::default();
    let mut add = |name: &str, bytes: &[u8]| -> Result<(), String> {
        zip.start_file(name, options).map_err(|e| format!("skin pack: {e}"))?;
        zip.write_all(bytes).map_err(io)
    };
    let meta = json!({ "pack": {
        "pack_format": 34,
        "supported_formats": [15, 99],
        "description": "NextCraft: ваш скин"
    }});
    add("pack.mcmeta", meta.to_string().as_bytes())?;
    let base = "assets/minecraft/textures/entity";
    for name in ["alex", "ari", "efe", "kai", "makena", "noor", "steve", "sunny", "zuri"] {
        for model in ["wide", "slim"] {
            add(&format!("{base}/player/{model}/{name}.png"), &skin)?;
        }
    }
    zip.finish().map_err(|e| format!("skin pack: {e}"))?;
    enable_pack(&game_dir.join("options.txt"), SKIN_PACK).map_err(io)
}

const MENU_PACK: &str = "nextcraft_menu.zip";
const PHONK_PACK: &str = "nextcraft_phonk.zip";
const BLUR_META: &str = "{\n  \"texture\": {\n    \"blur\": true\n  }\n}\n";

/// The phonk flag lives next to `data/` so the UI toggle survives restarts
/// and the launch path does not need the frontend state.
fn phonk_enabled() -> bool {
    crate::paths::data_root()
        .map(|root| root.join("phonk.flag").is_file())
        .unwrap_or(false)
}

/// Replaces the main-menu title ("MINECRAFT" -> "NEXTCRAFT"), its edition
/// subtitle, the rotating panorama background and the splash texts. Always
/// applied: the menu is part of the launcher branding.
pub fn apply_menu(game_dir: &Path) -> Result<(), String> {
    let io = |e: std::io::Error| format!("menu pack: {e}");
    let dir = game_dir.join("resourcepacks");
    fs::create_dir_all(&dir).map_err(io)?;
    let mut zip = zip::ZipWriter::new(fs::File::create(dir.join(MENU_PACK)).map_err(io)?);
    let options = zip::write::SimpleFileOptions::default();
    let mut add = |name: &str, bytes: &[u8]| -> Result<(), String> {
        zip.start_file(name, options).map_err(|e| format!("menu pack: {e}"))?;
        zip.write_all(bytes).map_err(io)
    };
    let meta = json!({ "pack": {
        "pack_format": 34,
        "supported_formats": [15, 99],
        "description": "NextCraft: фирменное меню"
    }});
    add("pack.mcmeta", meta.to_string().as_bytes())?;
    let title = "assets/minecraft/textures/gui/title";
    add(&format!("{title}/minecraft.png"), include_bytes!("../resources/menu/minecraft.png"))?;
    add(&format!("{title}/minceraft.png"), include_bytes!("../resources/menu/minceraft.png"))?;
    add(&format!("{title}/edition.png"), include_bytes!("../resources/menu/edition.png"))?;
    add(&format!("{title}/mojangstudios.png"), include_bytes!("../resources/menu/mojangstudios.png"))?;
    for name in ["minecraft", "minceraft", "edition"] {
        add(&format!("{title}/{name}.png.mcmeta"), BLUR_META.as_bytes())?;
    }
    for i in 0..6 {
        let (name, bytes): (&str, &[u8]) = match i {
            0 => ("panorama_0.png", include_bytes!("../resources/menu/panorama_0.png")),
            1 => ("panorama_1.png", include_bytes!("../resources/menu/panorama_1.png")),
            2 => ("panorama_2.png", include_bytes!("../resources/menu/panorama_2.png")),
            3 => ("panorama_3.png", include_bytes!("../resources/menu/panorama_3.png")),
            4 => ("panorama_4.png", include_bytes!("../resources/menu/panorama_4.png")),
            _ => ("panorama_5.png", include_bytes!("../resources/menu/panorama_5.png")),
        };
        add(&format!("{title}/background/{name}"), bytes)?;
    }
    add("assets/minecraft/texts/splashes.txt", include_bytes!("../resources/menu/splashes.txt"))?;
    add("assets/nextcraft/sounds/ui_click.ogg", include_bytes!("../resources/menu/ui_click.ogg"))?;
    let sounds = json!({ "ui.button.click": { "sounds": [
        { "name": "nextcraft:ui_click", "type": "sound" }
    ]}});
    add("assets/minecraft/sounds.json", sounds.to_string().as_bytes())?;
    zip.finish().map_err(|e| format!("menu pack: {e}"))?;
    enable_pack(&game_dir.join("options.txt"), MENU_PACK).map_err(io)?;

    // Phonk mode: a purple recolour of the same menu pack, enabled on top of
    // it so the title, panorama and splashes go violet. Removed when off.
    if phonk_enabled() {
        let mut zip = zip::ZipWriter::new(fs::File::create(dir.join(PHONK_PACK)).map_err(io)?);
        let options = zip::write::SimpleFileOptions::default();
        let mut add = |name: &str, bytes: &[u8]| -> Result<(), String> {
            zip.start_file(name, options).map_err(|e| format!("phonk pack: {e}"))?;
            zip.write_all(bytes).map_err(io)
        };
        let meta = json!({ "pack": {
            "pack_format": 34,
            "supported_formats": [15, 99],
            "description": "NextCraft: #PHONKMODE"
        }});
        add("pack.mcmeta", meta.to_string().as_bytes())?;
        let title = "assets/minecraft/textures/gui/title";
        add(&format!("{title}/minecraft.png"), include_bytes!("../resources/menu-phonk/minecraft.png"))?;
        add(&format!("{title}/minceraft.png"), include_bytes!("../resources/menu-phonk/minceraft.png"))?;
        add(&format!("{title}/edition.png"), include_bytes!("../resources/menu-phonk/edition.png"))?;
        add(&format!("{title}/mojangstudios.png"), include_bytes!("../resources/menu-phonk/mojangstudios.png"))?;
        for name in ["minecraft", "minceraft", "edition"] {
            add(&format!("{title}/{name}.png.mcmeta"), BLUR_META.as_bytes())?;
        }
        for i in 0..6 {
            let (name, bytes): (&str, &[u8]) = match i {
                0 => ("panorama_0.png", include_bytes!("../resources/menu-phonk/panorama_0.png")),
                1 => ("panorama_1.png", include_bytes!("../resources/menu-phonk/panorama_1.png")),
                2 => ("panorama_2.png", include_bytes!("../resources/menu-phonk/panorama_2.png")),
                3 => ("panorama_3.png", include_bytes!("../resources/menu-phonk/panorama_3.png")),
                4 => ("panorama_4.png", include_bytes!("../resources/menu-phonk/panorama_4.png")),
                _ => ("panorama_5.png", include_bytes!("../resources/menu-phonk/panorama_5.png")),
            };
            add(&format!("{title}/background/{name}"), bytes)?;
        }
        add("assets/minecraft/texts/splashes.txt", include_bytes!("../resources/menu-phonk/splashes.txt"))?;
        zip.finish().map_err(|e| format!("phonk pack: {e}"))?;
        enable_pack(&game_dir.join("options.txt"), PHONK_PACK).map_err(io)?;
    } else {
        let _ = fs::remove_file(dir.join(PHONK_PACK));
        disable_pack(&game_dir.join("options.txt"), PHONK_PACK).map_err(io)?;
    }
    Ok(())
}

fn enable_pack(options: &Path, pack: &str) -> std::io::Result<()> {
    let text = fs::read_to_string(options).unwrap_or_default();
    let entry = format!("file/{pack}");
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let index = lines.iter().position(|l| l.starts_with("resourcePacks:"));
    let mut packs: Vec<String> = index
        .and_then(|i| serde_json::from_str(&lines[i]["resourcePacks:".len()..]).ok())
        .unwrap_or_default();
    if packs.is_empty() {
        packs.push("vanilla".to_string());
    }
    packs.retain(|p| p != &entry);
    packs.push(entry); // last entry has the highest priority
    let line = format!("resourcePacks:{}", json!(packs));
    match index {
        Some(i) => lines[i] = line,
        None => lines.push(line),
    }
    fs::write(options, lines.join("\n") + "\n")
}

fn disable_pack(options: &Path, pack: &str) -> std::io::Result<()> {
    let text = match fs::read_to_string(options) {
        Ok(text) => text,
        Err(_) => return Ok(()),
    };
    let entry = format!("file/{pack}");
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let Some(index) = lines.iter().position(|l| l.starts_with("resourcePacks:")) else {
        return Ok(());
    };
    let mut packs: Vec<String> = serde_json::from_str(&lines[index]["resourcePacks:".len()..])
        .unwrap_or_default();
    let before = packs.len();
    packs.retain(|p| p != &entry);
    if packs.len() == before {
        return Ok(());
    }
    lines[index] = format!("resourcePacks:{}", json!(packs));
    fs::write(options, lines.join("\n") + "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skin_pack_is_written_enabled_and_removed() {
        let temp = tempfile::tempdir().unwrap();
        let (game, user) = (temp.path().join("game"), temp.path().join("user"));
        fs::create_dir_all(&game).unwrap();
        fs::create_dir_all(&user).unwrap();
        fs::write(game.join("options.txt"), "version:3955\nresourcePacks:[\"vanilla\",\"file/a.zip\"]\n").unwrap();
        fs::write(skin_path(&user), b"png").unwrap();
        apply_skin(&game, &user).unwrap();
        apply_skin(&game, &user).unwrap();
        let text = fs::read_to_string(game.join("options.txt")).unwrap();
        assert_eq!(text, "version:3955\nresourcePacks:[\"vanilla\",\"file/a.zip\",\"file/nextcraft_skin.zip\"]\n");
        assert!(game.join("resourcepacks").join(SKIN_PACK).is_file());
        fs::remove_file(skin_path(&user)).unwrap();
        apply_skin(&game, &user).unwrap();
        assert!(!game.join("resourcepacks").join(SKIN_PACK).exists());
    }

    #[test]
    fn menu_pack_is_written_and_enabled_alongside_the_skin_pack() {
        let temp = tempfile::tempdir().unwrap();
        let (game, user) = (temp.path().join("game"), temp.path().join("user"));
        fs::create_dir_all(&game).unwrap();
        fs::create_dir_all(&user).unwrap();
        fs::write(skin_path(&user), b"png").unwrap();
        apply_skin(&game, &user).unwrap();
        apply_menu(&game).unwrap();
        let text = fs::read_to_string(game.join("options.txt")).unwrap();
        assert_eq!(text, "resourcePacks:[\"vanilla\",\"file/nextcraft_skin.zip\",\"file/nextcraft_menu.zip\"]\n");
        let pack = game.join("resourcepacks").join("nextcraft_menu.zip");
        let mut zip = zip::ZipArchive::new(fs::File::open(pack).unwrap()).unwrap();
        for name in [
            "pack.mcmeta",
            "assets/minecraft/textures/gui/title/minecraft.png",
            "assets/minecraft/textures/gui/title/edition.png",
            "assets/minecraft/textures/gui/title/background/panorama_5.png",
            "assets/minecraft/texts/splashes.txt",
        ] {
            assert!(zip.by_name(name).is_ok(), "{name} missing");
        }
    }

    #[test]
    fn source_jar_is_removed_only_next_to_its_mod() {
        let temp = tempfile::tempdir().unwrap();
        for name in ["a.jar", "a-sources.jar", "b-sources.jar"] {
            fs::write(temp.path().join(name), b"x").unwrap();
        }
        remove_source_jars(temp.path());
        assert!(temp.path().join("a.jar").exists() && temp.path().join("b-sources.jar").exists());
        assert!(!temp.path().join("a-sources.jar").exists());
    }

    #[test]
    fn unrecognised_jar_is_found_by_its_mod_id() {
        let temp = tempfile::tempdir().unwrap();
        let local = [("xaeros_minimap".to_string(), false)];
        // An empty folder makes no network request.
        let found = find_installed(&agent(1), temp.path(), "p", "xaeros-minimap", &local).unwrap();
        assert!(found.version_id.is_none() && !found.enabled);
        assert!(find_installed(&agent(1), temp.path(), "p", "sodium", &local).is_none());
    }

    /// Network test on a copy of a real mods folder (NEXTCRAFT_TEST_MODS).
    #[test]
    #[ignore]
    fn real_repair_adds_missing_libraries() {
        let source = std::env::var("NEXTCRAFT_TEST_MODS").expect("NEXTCRAFT_TEST_MODS");
        let temp = tempfile::tempdir().unwrap();
        for entry in fs::read_dir(source).unwrap().flatten() {
            fs::copy(entry.path(), temp.path().join(entry.file_name())).unwrap();
        }
        let client = agent(120);
        let added = repair_dependencies(&client, temp.path(), "1.21.1", "neoforge", &[]).unwrap();
        for (file, _, _) in &added {
            println!("added {file}");
        }
        assert!(repair_dependencies(&client, temp.path(), "1.21.1", "neoforge", &[]).unwrap().is_empty());
    }

    #[test]
    #[ignore]
    fn real_resource_pack_search_and_install() {
        let temp = tempfile::tempdir().unwrap();
        let client = agent(120);
        let found = modrinth::catalog_search(
            &client,
            &modrinth::CatalogQuery {
                project_type: "resourcepack",
                query: String::new(),
                minecraft_version: Some("1.21.1".into()),
                loader: None,
                category: None,
                sort: "downloads".into(),
                limit: 5,
                offset: 0,
            },
        )
        .unwrap();
        let hit = &found.hits[0];
        let file = install_pack(&client, temp.path(), &hit.project_id, "1.21.1", "minecraft").unwrap();
        println!("installed {} -> {file}", hit.title);
        assert!(temp.path().join(file).is_file());
    }

    /// Network test on a copy of a real mods folder (NEXTCRAFT_TEST_MODS).
    #[test]
    #[ignore]
    fn real_conflicts_and_categories() {
        let source = std::env::var("NEXTCRAFT_TEST_MODS").expect("NEXTCRAFT_TEST_MODS");
        let temp = tempfile::tempdir().unwrap();
        for entry in fs::read_dir(source).unwrap().flatten() {
            fs::copy(entry.path(), temp.path().join(entry.file_name())).unwrap();
        }
        let client = agent(120);
        remove_source_jars(temp.path());
        println!("source jars left: {}", fs::read_dir(temp.path()).unwrap().flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with("-sources.jar")).count());
        let categories = installed_categories(&client, temp.path()).unwrap();
        println!("categorised: {}", categories.len());
        let ids = ["sodium".to_string()];
        for slug in ["embeddium", "jei"] {
            let project = modrinth::get_project(&client, slug).unwrap();
            let version = modrinth::latest_compatible_version(&client, &project.id, "1.21.1", "neoforge").unwrap().unwrap();
            let found = find_conflicts(&client, temp.path(), &project.id, &version, &ids, &HashMap::new()).unwrap();
            println!("{slug}: {found:?}");
        }
    }
}
