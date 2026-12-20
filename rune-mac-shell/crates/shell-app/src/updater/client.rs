//! Hardened HTTPS client for fetching NanoDock update manifests and downloading verified
//! installer / portable packages with SHA-256 integrity checks.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::net::{IpAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use sha2::{Digest, Sha256};
use ureq::config::Config;
use ureq::http::Uri;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use super::model::{
    GITHUB_LATEST_API_URL, LATEST_MANIFEST_URL, ReleaseAsset, ReleaseManifest, is_valid_sha256_hex,
    parse_github_release_api_json, parse_sha256sums,
};

const MANIFEST_TIMEOUT_SECS: u64 = 15;
const DOWNLOAD_TIMEOUT_SECS: u64 = 300;
const MAX_MANIFEST_BYTES: usize = 512 * 1024;
const MAX_PACKAGE_BYTES: u64 = 512 * 1024 * 1024;
const ALLOWED_HOSTS: &[&str] = &[
    "github.com",
    "api.github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "github-releases.githubusercontent.com",
];

/// Validates that `raw_url` uses HTTPS on an allowlisted GitHub release host and does not resolve
/// to any private, loopback, or link-local IP address.
pub fn validate_release_url(raw_url: &str) -> Result<String, String> {
    let trimmed = raw_url.trim();
    let uri: Uri = trimmed
        .parse()
        .map_err(|_| "invalid release URL format".to_string())?;
    if uri.scheme_str() != Some("https") {
        return Err("only HTTPS release URLs are permitted".into());
    }
    let host = uri
        .host()
        .ok_or_else(|| "release URL missing host".to_string())?
        .to_ascii_lowercase();
    if !is_allowed_release_host(&host) {
        return Err(format!("untrusted update host `{host}`"));
    }
    let port = uri.port_u16().unwrap_or(443);
    if let Ok(addrs) = (host.as_str(), port).to_socket_addrs() {
        for addr in addrs {
            if is_ssrf_blocked_ip(addr.ip()) {
                return Err("refused private or loopback update address".into());
            }
        }
    }
    Ok(trimmed.to_owned())
}

pub(crate) fn is_allowed_release_host(host: &str) -> bool {
    let h = host.trim().to_ascii_lowercase();
    ALLOWED_HOSTS.iter().any(|&allowed| h == allowed)
}

fn is_ssrf_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_unspecified()
                || v4.is_multicast()
                || (v4.octets()[0] == 100 && (v4.octets()[1] & 0b1100_0000) == 64)
        }
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || ((v6.segments()[0] & 0xfe00) == 0xfc00)
                || ((v6.segments()[0] & 0xffc0) == 0xfe80)
        }
    }
}

fn build_native_tls_config() -> TlsConfig {
    TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build()
}

pub(crate) fn build_manifest_agent_config() -> Config {
    Config::builder()
        .https_only(true)
        .tls_config(build_native_tls_config())
        .timeout_global(Some(Duration::from_secs(MANIFEST_TIMEOUT_SECS)))
        .max_redirects(5)
        .build()
}

pub(crate) fn build_download_agent_config() -> Config {
    Config::builder()
        .https_only(true)
        .tls_config(build_native_tls_config())
        .timeout_global(Some(Duration::from_secs(DOWNLOAD_TIMEOUT_SECS)))
        .max_redirects(5)
        .build()
}

/// Lazily initialized shared HTTPS agent for small manifest/API/checksum fetches so consecutive
/// GitHub checks reuse TLS state and keep-alive connections with zero startup overhead.
fn shared_manifest_agent() -> &'static ureq::Agent {
    static MANIFEST_AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    MANIFEST_AGENT.get_or_init(|| build_manifest_agent_config().into())
}

fn fetch_small_https_text(url: &str, accept: &str) -> Result<String, String> {
    let safe_url = validate_release_url(url)?;
    let resp = shared_manifest_agent()
        .get(&safe_url)
        .header("User-Agent", concat!("NanoDock/", env!("CARGO_PKG_VERSION")))
        .header("Accept", accept)
        .call()
        .map_err(|e| format!("HTTP request failed: {e}"))?;
    let mut reader = resp
        .into_body()
        .into_reader()
        .take((MAX_MANIFEST_BYTES + 1) as u64);
    let mut buf = Vec::new();
    reader
        .read_to_end(&mut buf)
        .map_err(|e| format!("failed reading response body: {e}"))?;
    if buf.len() > MAX_MANIFEST_BYTES {
        return Err("update manifest exceeds 512 KiB safety limit".into());
    }
    String::from_utf8(buf).map_err(|_| "update manifest is not valid UTF-8".to_string())
}

/// Fetches the latest NanoDock [`ReleaseManifest`], preferring the CDN-hosted `latest.json`
/// asset and gracefully falling back to the GitHub Releases API + `SHA256SUMS.txt`.
pub fn fetch_latest_manifest() -> Result<ReleaseManifest, String> {
    if let Ok(raw) = fetch_small_https_text(LATEST_MANIFEST_URL, "application/json")
        && let Ok(manifest) = serde_json::from_str::<ReleaseManifest>(&raw)
        && !manifest.version.trim().is_empty()
    {
        return Ok(manifest);
    }

    let api_json = fetch_small_https_text(GITHUB_LATEST_API_URL, "application/vnd.github+json")?;
    let (mut manifest, sums_url) = parse_github_release_api_json(&api_json)?;
    if let Some(url) = sums_url
        && let Ok(sums_raw) = fetch_small_https_text(&url, "text/plain")
    {
        apply_sha256sums(&mut manifest, &parse_sha256sums(&sums_raw));
    }
    Ok(manifest)
}

pub(crate) fn apply_sha256sums(manifest: &mut ReleaseManifest, sums: &[(String, String)]) {
    for asset in [&mut manifest.installer, &mut manifest.portable]
        .into_iter()
        .flatten()
    {
        if let Some((_, hash)) = sums.iter().find(|(name, _)| {
            name.eq_ignore_ascii_case(&asset.filename)
                || (!asset.latest_filename.is_empty()
                    && name.eq_ignore_ascii_case(&asset.latest_filename))
        }) {
            asset.sha256 = hash.clone();
        }
    }
}

/// Computes lowercase hex SHA-256 of any local file on disk.
pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| format!("cannot open file for hashing: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 32 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("failed reading file for hashing: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(encode_hex_lower(&hasher.finalize()))
}

pub(crate) fn encode_hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Returns `%LOCALAPPDATA%\rune-mac-shell\updates` (creating it if needed).
pub fn updates_cache_dir() -> Result<PathBuf, String> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("rune-mac-shell").join("updates");
    fs::create_dir_all(&dir).map_err(|e| format!("failed to create updates directory: {e}"))?;
    Ok(dir)
}

/// Sanitizes an asset filename to a plain single-segment filename without path traversal.
pub(crate) fn sanitize_filename(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.contains(':')
    {
        return Err(format!("unsafe update filename `{raw}`"));
    }
    Ok(trimmed.to_owned())
}

/// Downloads `asset` into `dest_dir` with streaming SHA-256 computation and progress updates.
///
/// Refuses to proceed if `asset.sha256` is missing/invalid or does not match the downloaded bytes.
pub fn download_verified_asset<F>(
    asset: &ReleaseAsset,
    dest_dir: &Path,
    mut on_progress: F,
) -> Result<PathBuf, String>
where
    F: FnMut(u8),
{
    let expected_hash = asset.sha256.trim().to_ascii_lowercase();
    if !is_valid_sha256_hex(&expected_hash) {
        return Err("release package missing SHA-256 checksum; please download from GitHub".into());
    }
    let safe_name = sanitize_filename(&asset.filename)?;
    let final_path = dest_dir.join(&safe_name);

    // Reuse previously downloaded file if its SHA-256 already matches.
    if final_path.is_file()
        && let Ok(existing_hash) = sha256_file(&final_path)
        && existing_hash == expected_hash
    {
        on_progress(100);
        return Ok(final_path);
    }

    let safe_url = validate_release_url(&asset.url)?;
    let agent: ureq::Agent = build_download_agent_config().into();
    let resp = agent
        .get(&safe_url)
        .header("User-Agent", concat!("NanoDock/", env!("CARGO_PKG_VERSION")))
        .call()
        .map_err(|e| format!("download failed: {e}"))?;

    let content_len = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|&n| n > 0)
        .unwrap_or(asset.size_bytes);
    if content_len > MAX_PACKAGE_BYTES {
        return Err("update package exceeds 512 MiB safety limit".into());
    }

    let part_path = dest_dir.join(format!("{safe_name}.part"));
    let mut out_file =
        File::create(&part_path).map_err(|e| format!("failed to create staging file: {e}"))?;

    let mut reader = resp.into_body().into_reader();
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 32 * 1024];
    let mut downloaded: u64 = 0;
    let mut last_pct: u8 = 0;
    on_progress(0);

    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => {
                let _ = fs::remove_file(&part_path);
                return Err(format!("download stream interrupted: {e}"));
            }
        };
        downloaded = downloaded.saturating_add(n as u64);
        if downloaded > MAX_PACKAGE_BYTES {
            let _ = fs::remove_file(&part_path);
            return Err("downloaded package exceeded 512 MiB safety limit".into());
        }
        if let Err(e) = out_file.write_all(&buf[..n]) {
            let _ = fs::remove_file(&part_path);
            return Err(format!("failed writing update file: {e}"));
        }
        hasher.update(&buf[..n]);
        if let Some(raw_pct) = downloaded.saturating_mul(100).checked_div(content_len) {
            let pct = raw_pct.min(99) as u8;
            if pct != last_pct {
                last_pct = pct;
                on_progress(pct);
            }
        }
    }

    if let Err(e) = out_file.flush() {
        let _ = fs::remove_file(&part_path);
        return Err(format!("failed flushing update file: {e}"));
    }
    drop(out_file);

    let actual_hash = encode_hex_lower(&hasher.finalize());
    if actual_hash != expected_hash {
        let _ = fs::remove_file(&part_path);
        return Err("SHA-256 verification failed; downloaded package was discarded".into());
    }

    if final_path.exists() {
        let _ = fs::remove_file(&final_path);
    }
    fs::rename(&part_path, &final_path)
        .map_err(|e| format!("failed finalizing downloaded package: {e}"))?;
    on_progress(100);
    Ok(final_path)
}
