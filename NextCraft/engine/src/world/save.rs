//! Собственный формат чанков NextCraft — NCE1.
//! НЕ совместим с NCT1 (это формат обмена с Minecraft-бриджем).
//!
//! Layout (little-endian):
//!   magic   u32  = 'NCE1'
//!   version u32  = 1
//!   cx      i32, cz i32       — координаты чанка
//!   width   u16 = 16, height  u16 = WORLD_HEIGHT, depth u16 = 16
//!   flags   u32               (bit0 = dirty/edited, reserved)
//!   data    u8[width*depth*height] — блоки, idx = x + z*16 + y*256

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use crate::world::{CHUNK_SIZE, WORLD_HEIGHT};

const MAGIC: u32 = u32::from_le_bytes(*b"NCE1");
const VERSION: u32 = 1;
const HEADER_LEN: usize = 4 + 4 + 4 + 4 + 2 + 2 + 2 + 4;

pub fn chunk_file(dir: &Path, cx: i32, cz: i32) -> PathBuf {
    dir.join(format!("{cx}_{cz}.nce"))
}

/// Сохраняет чанк. `edited` помечает пользовательские изменения.
pub fn save_chunk(dir: &Path, cx: i32, cz: i32, blocks: &[u8], edited: bool) -> Result<(), String> {
    let expected = CHUNK_SIZE * CHUNK_SIZE * WORLD_HEIGHT;
    if blocks.len() != expected {
        return Err(format!("bad chunk data len {} != {expected}", blocks.len()));
    }
    fs::create_dir_all(dir).map_err(|e| format!("mkdir {}: {e}", dir.display()))?;
    let path = chunk_file(dir, cx, cz);
    let tmp = path.with_extension("nce.tmp");
    let mut buf = Vec::with_capacity(HEADER_LEN + blocks.len());
    buf.extend_from_slice(&MAGIC.to_le_bytes());
    buf.extend_from_slice(&VERSION.to_le_bytes());
    buf.extend_from_slice(&cx.to_le_bytes());
    buf.extend_from_slice(&cz.to_le_bytes());
    buf.extend_from_slice(&(CHUNK_SIZE as u16).to_le_bytes());
    buf.extend_from_slice(&(WORLD_HEIGHT as u16).to_le_bytes());
    buf.extend_from_slice(&(CHUNK_SIZE as u16).to_le_bytes());
    buf.extend_from_slice(&(if edited { 1u32 } else { 0u32 }).to_le_bytes());
    buf.extend_from_slice(blocks);

    {
        let mut f = fs::File::create(&tmp)
            .map_err(|e| format!("create {}: {e}", tmp.display()))?;
        f.write_all(&buf).map_err(|e| format!("write {}: {e}", tmp.display()))?;
        f.sync_all().ok();
    }
    fs::rename(&tmp, &path).map_err(|e| format!("rename {}: {e}", path.display()))?;
    Ok(())
}

/// Загружает чанк. Возвращает None, если файла нет или он повреждён
/// (тогда мир просто перегенерируется — честная деградация).
pub fn load_chunk(dir: &Path, cx: i32, cz: i32) -> Option<Vec<u8>> {
    let path = chunk_file(dir, cx, cz);
    let mut f = fs::File::open(&path).ok()?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    if buf.len() < HEADER_LEN + CHUNK_SIZE * CHUNK_SIZE * WORLD_HEIGHT {
        return None;
    }
    let mut rd = &buf[..];
    let mut magic = [0u8; 4];
    rd.read_exact(&mut magic).ok()?;
    if u32::from_le_bytes(magic) != MAGIC {
        return None;
    }
    let mut version = [0u8; 4];
    rd.read_exact(&mut version).ok()?;
    if u32::from_le_bytes(version) != VERSION {
        return None;
    }
    let mut coords = [0u8; 8];
    rd.read_exact(&mut coords).ok()?;
    let fx = i32::from_le_bytes(coords[0..4].try_into().ok()?);
    let fz = i32::from_le_bytes(coords[4..8].try_into().ok()?);
    if fx != cx || fz != cz {
        return None;
    }
    let mut dims = [0u8; 6];
    rd.read_exact(&mut dims).ok()?;
    if u16::from_le_bytes(dims[0..2].try_into().ok()?) as usize != CHUNK_SIZE
        || u16::from_le_bytes(dims[2..4].try_into().ok()?) as usize != WORLD_HEIGHT
        || u16::from_le_bytes(dims[4..6].try_into().ok()?) as usize != CHUNK_SIZE
    {
        return None;
    }
    let mut flags = [0u8; 4];
    rd.read_exact(&mut flags).ok()?;
    let _edited = u32::from_le_bytes(flags) & 1 != 0;
    let need = CHUNK_SIZE * CHUNK_SIZE * WORLD_HEIGHT;
    if rd.len() < need {
        return None;
    }
    Some(rd[..need].to_vec())
}

/// Удаляет файл чанка (например, после выгрузки редактированного мира —
/// не используется в L8, оставлено для будущего «сброса чанка»).
#[allow(dead_code)]
pub fn delete_chunk(dir: &Path, cx: i32, cz: i32) -> Result<(), String> {
    let path = chunk_file(dir, cx, cz);
    if path.exists() {
        fs::remove_file(&path).map_err(|e| format!("remove {}: {e}", path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_load_roundtrip() {
        let dir = tempfile_dir();
        let mut blocks = vec![0u8; CHUNK_SIZE * CHUNK_SIZE * WORLD_HEIGHT];
        blocks[mesh_idx(3, 4, 20)] = 7;
        blocks[mesh_idx(0, 0, 0)] = 9;
        save_chunk(&dir, 5, -3, &blocks, true).unwrap();
        let loaded = load_chunk(&dir, 5, -3).unwrap();
        assert_eq!(loaded, blocks);
        // Чужие координаты не читаются.
        assert!(load_chunk(&dir, 5, -4).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    fn mesh_idx(x: usize, z: usize, y: i32) -> usize {
        x + z * CHUNK_SIZE + y as usize * CHUNK_SIZE * CHUNK_SIZE
    }

    fn tempfile_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nce-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }
}
