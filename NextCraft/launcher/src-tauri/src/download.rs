use sha1::{Digest, Sha1};
use ureq::Agent;

pub const USER_AGENT: &str = "NextCraft-Launcher/0.1";
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use zip::ZipArchive;

/// Optimized HTTP agent with better timeouts for network operations
pub fn optimized_agent() -> Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))  // Faster connection timeout (was 30s)
        .timeout_read(Duration::from_secs(60))     // Optimized read timeout (was 120s)
        .build()
}

pub fn sha1_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path)
        .map_err(|error| format!("failed to open {}: {error}", path.display()))?;
    let mut hasher = Sha1::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

pub fn verify_file(path: &Path, sha1: &str, size: u64) -> bool {
    let Ok(metadata) = fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() || metadata.len() != size {
        return false;
    }
    sha1_file(path)
        .map(|actual| actual.eq_ignore_ascii_case(sha1))
        .unwrap_or(false)
}

pub fn download_to_path(
    agent: &Agent,
    url: &str,
    dest: &Path,
    sha1: &str,
    size: u64,
    cancel: &AtomicBool,
    on_bytes: &dyn Fn(u64),
) -> Result<bool, String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("cancelled".to_string());
    }
    if verify_file(dest, sha1, size) {
        return Ok(true);
    }

    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("failed to create {}: {error}", parent.display()))?;
    }

    let mut tmp_os = dest.as_os_str().to_os_string();
    tmp_os.push(".part");
    let tmp = PathBuf::from(tmp_os);

    let result = (|| -> Result<(), String> {
        let mut output = File::create(&tmp)
            .map_err(|error| format!("failed to create {}: {error}", tmp.display()))?;
        let response = agent
            .get(url)
            .set("User-Agent", USER_AGENT)
            .call()
            .map_err(|error| format!("download failed for {url}: {error}"))?;
        let status = response.status();
        if !(200..300).contains(&status) {
            return Err(format!("download returned {status} for {url}"));
        }
        let mut reader = response.into_reader();
        let mut buffer = [0u8; 128 * 1024];
        let mut written = 0u64;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelled".to_string());
            }
            let read = reader
                .read(&mut buffer)
                .map_err(|error| format!("failed to read download {url}: {error}"))?;
            if read == 0 {
                break;
            }
            output
                .write_all(&buffer[..read])
                .map_err(|error| format!("failed to write {}: {error}", tmp.display()))?;
            written += read as u64;
            on_bytes(read as u64);
        }
        output
            .flush()
            .map_err(|error| format!("failed to flush {}: {error}", tmp.display()))?;
        drop(output);

        if written != size {
            return Err(format!(
                "size mismatch for {}: expected {size}, got {written}",
                dest.display()
            ));
        }
        let actual = sha1_file(&tmp)?;
        if !actual.eq_ignore_ascii_case(sha1) {
            return Err(format!("sha1 mismatch for {}", dest.display()));
        }
        if dest.exists() {
            fs::remove_file(dest)
                .map_err(|error| format!("failed to replace {}: {error}", dest.display()))?;
        }
        fs::rename(&tmp, dest).map_err(|error| {
            format!(
                "failed to move {} -> {}: {error}",
                tmp.display(),
                dest.display()
            )
        })?;
        Ok(())
    })();

    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result?;
    Ok(false)
}

pub fn download_to_path_no_hash(
    agent: &Agent,
    url: &str,
    dest: &Path,
    cancel: &AtomicBool,
    on_bytes: &dyn Fn(u64),
) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("cancelled".to_string());
    }
    if dest.exists() {
        return Ok(());
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("failed to create {}: {error}", parent.display()))?;
    }
    let mut tmp_os = dest.as_os_str().to_os_string();
    tmp_os.push(".part");
    let tmp = PathBuf::from(tmp_os);

    let result = (|| -> Result<(), String> {
        let mut output = File::create(&tmp)
            .map_err(|error| format!("failed to create {}: {error}", tmp.display()))?;
        let response = agent
            .get(url)
            .set("User-Agent", USER_AGENT)
            .call()
            .map_err(|error| format!("download failed for {url}: {error}"))?;
        let status = response.status();
        if !(200..300).contains(&status) {
            return Err(format!("download returned {status} for {url}"));
        }
        let mut reader = response.into_reader();
        let mut buffer = [0u8; 128 * 1024];
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelled".to_string());
            }
            let read = reader
                .read(&mut buffer)
                .map_err(|error| format!("failed to read download {url}: {error}"))?;
            if read == 0 {
                break;
            }
            output
                .write_all(&buffer[..read])
                .map_err(|error| format!("failed to write {}: {error}", tmp.display()))?;
            on_bytes(read as u64);
        }
        output
            .flush()
            .map_err(|error| format!("failed to flush {}: {error}", tmp.display()))?;
        drop(output);
        if dest.exists() {
            fs::remove_file(dest)
                .map_err(|error| format!("failed to replace {}: {error}", dest.display()))?;
        }
        fs::rename(&tmp, dest).map_err(|error| {
            format!(
                "failed to move {} -> {}: {error}",
                tmp.display(),
                dest.display()
            )
        })?;
        Ok(())
    })();

    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

pub fn extract_zip_safe(zip_path: &Path, dest: &Path) -> Result<usize, String> {
    let file = File::open(zip_path)
        .map_err(|error| format!("failed to open {}: {error}", zip_path.display()))?;
    let mut archive = ZipArchive::new(file)
        .map_err(|error| format!("failed to read zip {}: {error}", zip_path.display()))?;
    fs::create_dir_all(dest)
        .map_err(|error| format!("failed to create {}: {error}", dest.display()))?;

    let mut extracted = 0usize;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| format!("failed to read zip entry {index}: {error}"))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().replace('\\', "/");
        let path = Path::new(&name);
        if path.is_absolute() || name.contains("..") {
            return Err(format!("unsafe zip entry path: {name}"));
        }
        let target = dest.join(path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("failed to create {}: {error}", parent.display()))?;
        }
        let mut output = File::create(&target)
            .map_err(|error| format!("failed to create {}: {error}", target.display()))?;
        io::copy(&mut entry, &mut output)
            .map_err(|error| format!("failed to extract {}: {error}", target.display()))?;
        extracted += 1;
    }
    Ok(extracted)
}

pub fn extract_native_jar(jar: &Path, natives_dir: &Path) -> Result<usize, String> {
    let file = File::open(jar)
        .map_err(|error| format!("failed to open {}: {error}", jar.display()))?;
    let mut archive = ZipArchive::new(file)
        .map_err(|error| format!("failed to read jar {}: {error}", jar.display()))?;
    fs::create_dir_all(natives_dir)
        .map_err(|error| format!("failed to create {}: {error}", natives_dir.display()))?;

    let mut extracted = 0usize;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| format!("failed to read jar entry {index}: {error}"))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_string();
        let lower = name.to_lowercase();
        if !lower.ends_with(".dll") {
            continue;
        }
        let Some(file_name) = Path::new(&name).file_name().and_then(|value| value.to_str()) else {
            continue;
        };
        if file_name.is_empty() || file_name.contains("..") {
            continue;
        }
        let target = natives_dir.join(file_name);
        let mut output = File::create(&target)
            .map_err(|error| format!("failed to create {}: {error}", target.display()))?;
        io::copy(&mut entry, &mut output)
            .map_err(|error| format!("failed to extract {}: {error}", target.display()))?;
        extracted += 1;
    }
    Ok(extracted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::atomic::AtomicBool;
    use zip::write::SimpleFileOptions;

    #[test]
    fn verify_file_checks_sha1_and_size() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("data.bin");
        fs::write(&path, b"hello").unwrap();
        let sha1 = sha1_file(&path).unwrap();
        assert!(verify_file(&path, &sha1, 5));
        assert!(!verify_file(&path, &sha1, 6));
        assert!(!verify_file(&path, "0000000000000000000000000000000000000000", 5));
        assert!(!verify_file(&temp.path().join("missing"), &sha1, 5));
    }

    #[test]
    fn download_to_path_skips_verified_existing_file() {
        let temp = tempfile::tempdir().unwrap();
        let dest = temp.path().join("already.bin");
        fs::write(&dest, b"cached").unwrap();
        let sha1 = sha1_file(&dest).unwrap();
        let agent = Agent::new();
        let cancel = AtomicBool::new(false);
        let result = download_to_path(
            &agent,
            "http://127.0.0.1:9/should-not-be-called",
            &dest,
            &sha1,
            6,
            &cancel,
            &|_| {},
        );
        assert_eq!(result.unwrap(), true);
    }

    #[test]
    fn extract_native_jar_extracts_only_dll_files() {
        let temp = tempfile::tempdir().unwrap();
        let jar = temp.path().join("natives.jar");
        {
            let file = File::create(&jar).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let options = SimpleFileOptions::default();
            for (name, data) in [
                ("lwjgl.dll", b"dll-a".as_slice()),
                ("sub/glfw.dll", b"dll-b".as_slice()),
                ("readme.txt", b"text".as_slice()),
                ("META-INF/MANIFEST.MF", b"manifest".as_slice()),
            ] {
                writer.start_file(name, options).unwrap();
                writer.write_all(data).unwrap();
            }
            writer.finish().unwrap();
        }
        let natives = temp.path().join("natives");
        let extracted = extract_native_jar(&jar, &natives).unwrap();
        assert_eq!(extracted, 2);
        assert!(natives.join("lwjgl.dll").exists());
        assert!(natives.join("glfw.dll").exists());
        assert!(!natives.join("readme.txt").exists());
        assert!(!natives.join("MANIFEST.MF").exists());
    }
}
