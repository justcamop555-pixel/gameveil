//! External image handling.
//!
//! Discord does not download images referenced in an activity itself on the
//! Rich Presence path; the game is expected to upload them through Discord's
//! media proxy (`POST https://{cdn}/external-assets`), which returns an
//! `external_asset_path` such as `mp:1234567890/1234567890.png`. That path is
//! then sent as `large_image` / `small_image`.
//!
//! GameVeil performs this upload for any `http(s)://` image URL before sending
//! the activity. If the upload fails (Discord unreachable, rate limited, …)
//! the original URL is kept as a best-effort fallback.

use std::collections::HashMap;
use std::io::Read;
use std::time::Duration;

use serde_json::Value;

use super::activity::Activity;

/// Size of the `hash` value Discord expects when requesting an asset upload.
///
/// The client hashes the image bytes and sends the hash as the `hash`
/// multipart field. Discord uses the value to deduplicate uploads; the exact
/// algorithm is not part of the public documentation, so a hex digest of the
/// bytes is used.
pub const UPLOAD_HASH_HEX_LEN: usize = 32;

const USER_AGENT: &str = concat!("GameVeil/", env!("CARGO_PKG_VERSION"));
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(15);

/// Result of uploading an external image to Discord's media proxy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadedAsset {
    /// The `mp:...` path to use in the activity.
    pub asset_path: String,
}

/// True when `value` is an http(s) URL.
pub fn is_http_url(value: &str) -> bool {
    let lower = value.trim().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

/// Replace every `http(s)://` image in `activity` with its Discord media
/// proxy path (`mp:...`). Images that fail to upload are left untouched and
/// reported as human readable warnings; a failure here is never fatal for the
/// activity itself.
pub fn proxy_activity_images(
    activity: &mut Activity,
    client_id: &str,
    cdn_host: &str,
) -> Vec<String> {
    let mut warnings = Vec::new();
    let mut cache: HashMap<String, Result<String, String>> = HashMap::new();
    for (label, slot) in [
        ("Large image", &mut activity.large_image),
        ("Small image", &mut activity.small_image),
    ] {
        let Some(url) = slot.clone() else { continue };
        if !is_http_url(&url) {
            continue;
        }
        let resolved = cache
            .entry(url.clone())
            .or_insert_with(|| {
                upload_external_image(&url, client_id, cdn_host).map(|asset| asset.asset_path)
            })
            .clone();
        match resolved {
            Ok(asset_path) => *slot = Some(asset_path),
            Err(err) => warnings.push(format!(
                "{label}: {err}. The original URL will be sent instead."
            )),
        }
    }
    warnings
}

/// Download the image at `url` and upload it through Discord's media proxy.
///
/// `cdn_host` is the CDN host reported by Discord in the `READY` event
/// (usually `cdn.discordapp.com`). `client_id` is the application the asset
/// belongs to.
pub fn upload_external_image(
    url: &str,
    client_id: &str,
    cdn_host: &str,
) -> Result<UploadedAsset, String> {
    let bytes = download(url)?;
    let filename = filename_from_url(url);
    upload_bytes(&bytes, &filename, client_id, cdn_host)
}

/// Download an image, following redirects, with a size cap.
fn download(url: &str) -> Result<Vec<u8>, String> {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(UPLOAD_TIMEOUT))
        .user_agent(USER_AGENT)
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let response = agent
        .get(url)
        .call()
        .map_err(|err| format!("could not download {url}: {err}"))?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(format!("could not download {url}: HTTP {status}"));
    }
    let mut bytes = Vec::new();
    response
        .into_body()
        .into_reader()
        .take(MAX_IMAGE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| format!("could not download {url}: {err}"))?;
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(format!("{url} is larger than {MAX_IMAGE_BYTES} bytes"));
    }
    if bytes.is_empty() {
        return Err(format!("{url} returned no data"));
    }
    Ok(bytes)
}

/// Largest image we are willing to download and upload (Discord accepts up to
/// 8 MiB for external assets).
const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;

/// Upload raw image bytes and return the `mp:` asset path.
pub fn upload_bytes(
    bytes: &[u8],
    filename: &str,
    client_id: &str,
    cdn_host: &str,
) -> Result<UploadedAsset, String> {
    let cdn_host = cdn_host
        .trim()
        .trim_start_matches("//")
        .trim_end_matches('/');
    let cdn_host = if cdn_host.is_empty() {
        "cdn.discordapp.com"
    } else {
        cdn_host
    };
    // Discord reports a bare host (`cdn.discordapp.com`). A full base URL is
    // also accepted so the upload path can be exercised against a local mock.
    let url = if cdn_host.contains("://") {
        format!("{cdn_host}/external-assets")
    } else {
        format!("https://{cdn_host}/external-assets")
    };

    use ureq::unversioned::multipart::{Form, Part};

    let hash = hash_bytes(bytes);
    let content_type = guess_content_type(filename, bytes);
    let part = Part::bytes(bytes)
        .file_name(filename)
        .mime_str(content_type)
        .map_err(|err| format!("invalid image content type {content_type}: {err}"))?;
    // Form borrows its field names and values, so keep them alive.
    let form = Form::new()
        .text("client_id", client_id)
        .text("hash", &hash)
        .part("file", part);

    let config = ureq::Agent::config_builder()
        .timeout_global(Some(UPLOAD_TIMEOUT))
        .user_agent(USER_AGENT)
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let response = agent
        .post(&url)
        .send(form)
        .map_err(|err| format!("image upload failed: {err}"))?;

    let status = response.status().as_u16();
    let body = response
        .into_body()
        .read_to_string()
        .map_err(|err| format!("image upload failed while reading the response: {err}"))?;
    if !(200..300).contains(&status) {
        return Err(format!(
            "image upload failed: HTTP {status}: {}",
            body.trim()
        ));
    }
    let json: Value = serde_json::from_str(&body).map_err(|_| {
        format!(
            "image upload returned an unexpected response: {}",
            body.trim()
        )
    })?;
    let asset_path = json
        .get("external_asset_path")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            format!(
                "image upload response had no external_asset_path: {}",
                body.trim()
            )
        })?;
    Ok(UploadedAsset {
        asset_path: asset_path.to_string(),
    })
}

/// A short hex digest used as the `hash` multipart field. Two 64-bit FNV-1a
/// hashes (forward and reversed input) are combined so that trivial
/// reorderings still produce different values.
fn hash_bytes(bytes: &[u8]) -> String {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut forward = OFFSET;
    for &b in bytes {
        forward ^= u64::from(b);
        forward = forward.wrapping_mul(PRIME);
    }
    let mut backward = OFFSET ^ (bytes.len() as u64).rotate_left(7);
    for &b in bytes.iter().rev() {
        backward ^= u64::from(b);
        backward = backward.wrapping_mul(PRIME);
    }
    let mut out = format!("{forward:016x}{backward:016x}");
    out.truncate(UPLOAD_HASH_HEX_LEN);
    out
}

/// Pick a filename for the upload from the URL path, defaulting to `image.png`.
fn filename_from_url(url: &str) -> String {
    let without_query = url.split(['?', '#']).next().unwrap_or(url);
    let last = without_query.rsplit('/').next().unwrap_or("");
    let valid: String = last
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect();
    if valid.is_empty() || valid.starts_with('.') || !valid.contains('.') {
        "image.png".into()
    } else {
        valid
    }
}

/// Guess the MIME type from the magic bytes first (the source of truth) and
/// fall back to the file extension.
fn guess_content_type(filename: &str, bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return "image/png";
    }
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return "image/jpeg";
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return "image/gif";
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return "image/webp";
    }
    match filename
        .rsplit('.')
        .next()
        .map(|ext| ext.to_ascii_lowercase())
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("avif") => "image/avif",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_http_urls() {
        assert!(is_http_url("https://example.com/a.png"));
        assert!(is_http_url("HTTP://example.com/a.png"));
        assert!(!is_http_url("mp:123/abc.png"));
        assert!(!is_http_url("1234567890123456789"));
        assert!(!is_http_url("asset_name"));
    }

    #[test]
    fn filename_extraction() {
        assert_eq!(filename_from_url("https://i.imgur.com/abc.png"), "abc.png");
        assert_eq!(
            filename_from_url("https://example.com/path/photo.jpg?size=large#frag"),
            "photo.jpg"
        );
        assert_eq!(filename_from_url("https://example.com/"), "image.png");
        assert_eq!(
            filename_from_url("https://example.com/.hidden"),
            "image.png"
        );
        assert_eq!(
            filename_from_url("https://example.com/a%20b.png"),
            "a20b.png"
        );
    }

    #[test]
    fn content_type_guessing() {
        assert_eq!(
            guess_content_type("a.png", b"\x89PNG\r\n\x1a\nrest"),
            "image/png"
        );
        assert_eq!(guess_content_type("a.gif", b"GIF89a"), "image/gif");
        assert_eq!(
            guess_content_type("a.webp", b"RIFF\0\0\0\0WEBP"),
            "image/webp"
        );
        assert_eq!(
            guess_content_type("a.jpg", &[0xff, 0xd8, 0xff, 0xe0]),
            "image/jpeg"
        );
        assert_eq!(guess_content_type("mystery", b"GIF87a"), "image/gif");
        // Magic bytes win; unknown bytes fall back to the extension.
        assert_eq!(guess_content_type("a.png", b"not png"), "image/png");
        assert_eq!(
            guess_content_type("mystery", b"not an image"),
            "application/octet-stream"
        );
    }

    #[test]
    fn hash_is_stable_and_hex() {
        let a = hash_bytes(b"hello");
        let b = hash_bytes(b"hello");
        let c = hash_bytes(b"hellp");
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(a.len(), UPLOAD_HASH_HEX_LEN);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
    }
}
