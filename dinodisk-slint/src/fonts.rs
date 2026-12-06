use crate::smart::data_dir;
use slint::fontique_012::fontique;
use std::collections::HashSet;
use std::fs;
#[cfg(not(target_os = "android"))]
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

fn loaded_set() -> &'static Mutex<HashSet<String>> {
    static LOADED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    LOADED.get_or_init(|| {
        let mut s = HashSet::new();
        s.insert("Montserrat".to_string());
        Mutex::new(s)
    })
}

fn sanitize_family(family: &str) -> String {
    family
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

fn cache_dir_for(family: &str) -> PathBuf {
    data_dir().join("fonts").join(sanitize_family(family))
}

pub fn is_loaded(family: &str) -> bool {
    loaded_set().lock().unwrap().contains(family)
}

/// Register a list of raw TTF byte buffers into Slint's live fontique collection (must run on UI thread).
pub fn register_blobs_on_ui_thread(family: &str, blobs: Vec<Vec<u8>>) -> bool {
    if blobs.is_empty() {
        return false;
    }
    let mut collection = slint::fontique_012::shared_collection();
    let mut count = 0usize;
    for data in blobs {
        let blob = fontique::Blob::new(Arc::new(data));
        let registered = collection.register_fonts(blob, None);
        count += registered.len();
    }
    if count > 0 {
        loaded_set().lock().unwrap().insert(family.to_string());
        true
    } else {
        false
    }
}

/// Try loading cached `.ttf` files for `family` from disk (`%LOCALAPPDATA%\DinoDisk\fonts\<family>\`).
pub fn load_cached_blobs(family: &str) -> Vec<Vec<u8>> {
    let dir = cache_dir_for(family);
    let Ok(rd) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("ttf")).unwrap_or(false) {
            if let Ok(bytes) = fs::read(&p) {
                if bytes.len() > 1024 {
                    out.push(bytes);
                }
            }
        }
    }
    out
}

/// Download `Regular (400)` and `SemiBold (600)` TTFs from Google Fonts via Android HttpURLConnection and cache on disk.
#[cfg(target_os = "android")]
pub fn download_and_cache(family: &str) -> Result<Vec<Vec<u8>>, String> {
    let cached = load_cached_blobs(family);
    if !cached.is_empty() {
        return Ok(cached);
    }

    let encoded = family.trim().replace(' ', "+");
    let url = format!("https://fonts.googleapis.com/css2?family={encoded}:wght@400;600");
    let css_bytes = crate::android_storage::fetch_url_bytes(&url, "Mozilla/4.0")?;
    let css = String::from_utf8(css_bytes).map_err(|e| e.to_string())?;

    let mut ttf_urls: Vec<String> = Vec::new();
    let mut rest = css.as_str();
    while let Some(pos) = rest.find("url(") {
        let after = &rest[pos + 4..];
        let Some(end) = after.find(')') else { break };
        let raw_url = after[..end].trim().trim_matches(|c| c == '\'' || c == '"');
        if raw_url.starts_with("http") && raw_url.ends_with(".ttf") && !ttf_urls.iter().any(|u| u == raw_url) {
            ttf_urls.push(raw_url.to_string());
        }
        rest = &after[end + 1..];
    }
    if ttf_urls.is_empty() {
        return Err(format!("No TTF font URLs found for {family}"));
    }

    let dir = cache_dir_for(family);
    let _ = fs::create_dir_all(&dir);
    let mut blobs = Vec::new();
    for (idx, ttf_url) in ttf_urls.into_iter().take(3).enumerate() {
        if let Ok(buf) = crate::android_storage::fetch_url_bytes(&ttf_url, "Mozilla/4.0") {
            if buf.len() > 1024 {
                let _ = fs::write(dir.join(format!("weight_{idx}.ttf")), &buf);
                blobs.push(buf);
            }
        }
    }
    if blobs.is_empty() {
        return Err(format!("Failed downloading TTF files for {family}"));
    }
    Ok(blobs)
}

/// Download `Regular (400)`, `Medium (500)`, and `SemiBold (600)` TTFs from Google Fonts and cache on disk.
#[cfg(not(target_os = "android"))]
pub fn download_and_cache(family: &str) -> Result<Vec<Vec<u8>>, String> {
    let cached = load_cached_blobs(family);
    if !cached.is_empty() {
        return Ok(cached);
    }

    let encoded = family.trim().replace(' ', "+");
    let url = format!("https://fonts.googleapis.com/css2?family={encoded}:wght@400;500;600");

    // Non-woff2 User-Agent instructs Google Fonts to serve direct `.ttf` URLs
    let resp = ureq::get(&url)
        .set("User-Agent", "Mozilla/4.0")
        .timeout(std::time::Duration::from_secs(10))
        .call()
        .map_err(|e| format!("Google Fonts request failed for {family}: {e}"))?;

    let css = resp
        .into_string()
        .map_err(|e| format!("Failed reading Google Fonts CSS: {e}"))?;

    // Extract unique `https://...ttf` URLs from CSS `url(...)`
    let mut ttf_urls: Vec<String> = Vec::new();
    let mut rest = css.as_str();
    while let Some(pos) = rest.find("url(") {
        let after = &rest[pos + 4..];
        let Some(end) = after.find(')') else { break };
        let raw_url = after[..end].trim().trim_matches(|c| c == '\'' || c == '"');
        if raw_url.starts_with("http") && raw_url.ends_with(".ttf") && !ttf_urls.iter().any(|u| u == raw_url) {
            ttf_urls.push(raw_url.to_string());
        }
        rest = &after[end + 1..];
    }

    if ttf_urls.is_empty() {
        return Err(format!("No TTF font URLs found for {family}"));
    }

    let dir = cache_dir_for(family);
    let _ = fs::create_dir_all(&dir);

    let mut blobs = Vec::new();
    for (idx, ttf_url) in ttf_urls.into_iter().take(4).enumerate() {
        if let Ok(r) = ureq::get(&ttf_url)
            .timeout(std::time::Duration::from_secs(12))
            .call()
        {
            let mut buf = Vec::new();
            if r.into_reader().take(4 * 1024 * 1024).read_to_end(&mut buf).is_ok() && buf.len() > 1024 {
                let file_path = dir.join(format!("weight_{idx}.ttf"));
                let _ = fs::write(&file_path, &buf);
                blobs.push(buf);
            }
        }
    }

    if blobs.is_empty() {
        return Err(format!("Failed downloading TTF files for {family}"));
    }
    Ok(blobs)
}
