use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::Path;

/// Magic trailer format appended to the end of DinoDiskSetup.exe:
/// [stub exe bytes][payload.tar.zst bytes][u64 LE payload_len][32-byte SHA-256 of payload][b"DINOPKG1"]
const MAGIC: &[u8; 8] = b"DINOPKG1";
const TRAILER_LEN: usize = 8 + 32 + 8;

pub struct EmbeddedPayload {
    pub bytes: Vec<u8>,
}

/// Reads and SHA-256-verifies the zstd tar payload appended to the running executable.
pub fn load_embedded_payload() -> Result<EmbeddedPayload, String> {
    let exe_path =
        std::env::current_exe().map_err(|e| format!("Cannot locate setup executable: {e}"))?;
    let mut file = File::open(&exe_path).map_err(|e| format!("Cannot open setup binary: {e}"))?;
    let total_len = file
        .metadata()
        .map_err(|e| format!("Cannot stat setup binary: {e}"))?
        .len();

    if total_len < TRAILER_LEN as u64 {
        return Err("Installer binary is missing embedded payload".into());
    }

    file.seek(SeekFrom::End(-(TRAILER_LEN as i64)))
        .map_err(|e| format!("Seek trailer failed: {e}"))?;
    let mut trailer = [0u8; TRAILER_LEN];
    file.read_exact(&mut trailer)
        .map_err(|e| format!("Read trailer failed: {e}"))?;

    if &trailer[40..48] != MAGIC {
        return Err("No DinoDisk payload found in this setup executable".into());
    }

    let payload_len = u64::from_le_bytes(trailer[0..8].try_into().unwrap());
    let expected_sha = &trailer[8..40];

    if payload_len == 0 || payload_len + (TRAILER_LEN as u64) > total_len {
        return Err("Corrupted payload length in setup trailer".into());
    }

    let payload_offset = total_len - (TRAILER_LEN as u64) - payload_len;
    file.seek(SeekFrom::Start(payload_offset))
        .map_err(|e| format!("Seek payload failed: {e}"))?;

    let mut bytes = vec![0u8; payload_len as usize];
    file.read_exact(&mut bytes)
        .map_err(|e| format!("Read payload failed: {e}"))?;

    let actual_sha = Sha256::digest(&bytes);
    if actual_sha.as_slice() != expected_sha {
        return Err("Payload SHA-256 verification failed (file may be corrupted)".into());
    }

    Ok(EmbeddedPayload { bytes })
}

/// Extracts the zstd-compressed tar payload into `dest_dir`, calling `on_file` as entries unpack.
pub fn extract_payload<F>(payload: &EmbeddedPayload, dest_dir: &Path, mut on_file: F) -> Result<(), String>
where
    F: FnMut(&str, f32),
{
    fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Cannot create install folder {}: {e}", dest_dir.display()))?;

    let decoder = zstd::stream::read::Decoder::new(Cursor::new(&payload.bytes))
        .map_err(|e| format!("Failed to initialize zstd decoder: {e}"))?;
    let mut archive = tar::Archive::new(decoder);

    let entries = archive
        .entries()
        .map_err(|e| format!("Failed to read payload archive: {e}"))?;

    let mut count = 0u32;
    for entry_res in entries {
        let mut entry = entry_res.map_err(|e| format!("Corrupted archive entry: {e}"))?;
        let rel_path = entry
            .path()
            .map_err(|e| format!("Invalid archive path: {e}"))?
            .into_owned();

        // Guard against path traversal
        if rel_path.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
            continue;
        }

        let out_path = dest_dir.join(&rel_path);
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Cannot create dir {}: {e}", parent.display()))?;
        }

        let label = rel_path.to_string_lossy().to_string();
        count += 1;
        let frac = ((count as f32) / 5.0).min(0.95);
        on_file(&label, frac);

        if entry.header().entry_type().is_dir() {
            fs::create_dir_all(&out_path)
                .map_err(|e| format!("Failed to create dir {}: {e}", out_path.display()))?;
        } else {
            let out_file = File::create(&out_path)
                .map_err(|e| format!("Failed to create {}: {e}", out_path.display()))?;
            let mut writer = std::io::BufWriter::with_capacity(256 * 1024, out_file);
            std::io::copy(&mut entry, &mut writer)
                .map_err(|e| format!("Failed to write {}: {e}", out_path.display()))?;
        }
    }

    Ok(())
}
