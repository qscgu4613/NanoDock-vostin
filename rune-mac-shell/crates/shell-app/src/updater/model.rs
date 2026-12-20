//! Data structures, strict SemVer comparator, manifest parsers, and 4-locale status copy
//! for NanoDock's built-in auto-updater.

use std::cmp::Ordering;
use std::fmt;
use std::path::PathBuf;

use serde::Deserialize;
use shell_ui::UiLocale;

/// Current application version compiled from `Cargo.toml`.
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Primary CDN-backed update manifest uploaded by `.github/workflows/release.yml`.
pub const LATEST_MANIFEST_URL: &str =
    "https://github.com/DimoADE/NanoDock/releases/latest/download/latest.json";

/// Fallback GitHub Releases API endpoint when `latest.json` is unavailable.
pub const GITHUB_LATEST_API_URL: &str =
    "https://api.github.com/repos/DimoADE/NanoDock/releases/latest";

/// Public GitHub Releases landing page.
pub const RELEASES_PAGE_URL: &str = "https://github.com/DimoADE/NanoDock/releases";

/// Parsed semantic version (`MAJOR.MINOR.PATCH[-PRERELEASE]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Option<String>,
}

impl SemVer {
    /// Parses tags such as `"v0.1.7"`, `"0.1.7"`, or `"v0.2.0-rc.1"`.
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim().strip_prefix('v').or_else(|| raw.trim().strip_prefix('V')).unwrap_or(raw.trim());
        let without_build = trimmed.split('+').next()?.trim();
        if without_build.is_empty() {
            return None;
        }
        let (core, pre) = match without_build.split_once('-') {
            Some((c, p)) if !p.trim().is_empty() => (c, Some(p.trim().to_owned())),
            Some((c, _)) => (c, None),
            None => (without_build, None),
        };
        let mut parts = core.split('.');
        let major = parts.next()?.parse::<u64>().ok()?;
        let minor = parts.next()?.parse::<u64>().ok()?;
        let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            patch,
            pre,
        })
    }

    pub fn is_newer_than(&self, other: &Self) -> bool {
        self > other
    }
}

impl fmt::Display for SemVer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.pre {
            Some(pre) => write!(f, "{}.{}.{}-{pre}", self.major, self.minor, self.patch),
            None => write!(f, "{}.{}.{}", self.major, self.minor, self.patch),
        }
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (&self.pre, &other.pre) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(a), Some(b)) => compare_prerelease(a, b),
            })
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn compare_prerelease(a: &str, b: &str) -> Ordering {
    for (pa, pb) in a.split('.').zip(b.split('.')) {
        let ord = match (pa.parse::<u64>(), pb.parse::<u64>()) {
            (Ok(na), Ok(nb)) => na.cmp(&nb),
            (Ok(_), Err(_)) => Ordering::Less,
            (Err(_), Ok(_)) => Ordering::Greater,
            (Err(_), Err(_)) => pa.cmp(pb),
        };
        if ord != Ordering::Equal {
            return ord;
        }
    }
    a.split('.').count().cmp(&b.split('.').count())
}

/// How the running NanoDock copy was deployed on this PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallMode {
    /// Installed via Inno Setup (`unins000.exe` present next to `NanoDock.exe`).
    Installer,
    /// Standalone extracted portable bundle.
    Portable,
}

/// Downloadable release binary metadata.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ReleaseAsset {
    pub filename: String,
    #[serde(default)]
    pub latest_filename: String,
    pub url: String,
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub size_bytes: u64,
}

/// Machine-readable `latest.json` published by `packaging/windows/build-release.ps1`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ReleaseManifest {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub version: String,
    #[serde(default)]
    pub tag: String,
    #[serde(default)]
    pub published_at: String,
    #[serde(default)]
    pub release_url: String,
    #[serde(default)]
    pub notes: String,
    pub installer: Option<ReleaseAsset>,
    pub portable: Option<ReleaseAsset>,
}

fn default_schema_version() -> u32 {
    1
}

/// Actionable update candidate resolved for the current machine's [`InstallMode`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AvailableUpdate {
    pub version: String,
    pub tag: String,
    pub published_at: String,
    pub release_url: String,
    pub notes: String,
    pub mode: InstallMode,
    pub asset: Option<ReleaseAsset>,
}

impl AvailableUpdate {
    /// Resolves the preferred downloadable package for `mode` (falling back to the other asset if
    /// only one package type is present in the release).
    pub fn from_manifest(manifest: ReleaseManifest, mode: InstallMode) -> Self {
        let preferred = match mode {
            InstallMode::Installer => manifest.installer.clone().or(manifest.portable.clone()),
            InstallMode::Portable => manifest.portable.clone().or(manifest.installer.clone()),
        };
        let resolved_mode = match (&preferred, &manifest.installer, &manifest.portable) {
            (Some(a), Some(inst), _) if a.filename == inst.filename => InstallMode::Installer,
            (Some(a), _, Some(port)) if a.filename == port.filename => InstallMode::Portable,
            _ => mode,
        };
        let tag = if manifest.tag.trim().is_empty() {
            format!("v{}", manifest.version.trim().trim_start_matches('v'))
        } else {
            manifest.tag
        };
        let release_url = if manifest.release_url.trim().is_empty() {
            format!("https://github.com/DimoADE/NanoDock/releases/tag/{tag}")
        } else {
            manifest.release_url
        };
        Self {
            version: manifest.version.trim().trim_start_matches('v').to_owned(),
            tag,
            published_at: manifest.published_at,
            release_url,
            notes: manifest.notes,
            mode: resolved_mode,
            asset: preferred,
        }
    }

    pub fn has_verified_package(&self) -> bool {
        self.asset.as_ref().is_some_and(|a| is_valid_sha256_hex(&a.sha256))
    }
}

/// Live state exposed to the Settings → About page and background notifier.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum UpdateStatus {
    #[default]
    Idle,
    /// NanoDock-vostin: unofficial build, update checks are disabled.
    Disabled,
    Checking,
    UpToDate {
        checked_version: String,
    },
    Available(AvailableUpdate),
    Downloading {
        update: AvailableUpdate,
        percent: u8,
    },
    Verifying {
        update: AvailableUpdate,
    },
    Installing {
        version: String,
        staged_path: PathBuf,
    },
    Error {
        message: String,
        last_available: Option<AvailableUpdate>,
    },
}

impl UpdateStatus {
    pub fn available_update(&self) -> Option<&AvailableUpdate> {
        match self {
            Self::Available(u) | Self::Downloading { update: u, .. } | Self::Verifying { update: u } => {
                Some(u)
            }
            Self::Error { last_available, .. } => last_available.as_ref(),
            _ => None,
        }
    }

    pub fn is_busy(&self) -> bool {
        matches!(
            self,
            Self::Checking | Self::Downloading { .. } | Self::Verifying { .. } | Self::Installing { .. }
        )
    }

    /// Formats concise user-facing localized status copy for Settings → About.
    pub fn summary_text(&self, locale: UiLocale) -> String {
        match self {
            Self::Idle => match locale {
                UiLocale::ZhCn => format!("当前版本 v{CURRENT_VERSION}（尚未检查）"),
                UiLocale::ZhTw => format!("目前版本 v{CURRENT_VERSION}（尚未檢查）"),
                UiLocale::ZhHk => format!("目前版本 v{CURRENT_VERSION}（尚未檢查）"),
                UiLocale::EnUs => format!("Current v{CURRENT_VERSION} (not checked yet)"),
            },
            Self::Disabled => match locale {
                UiLocale::ZhCn => "此修改版不提供自动更新，请到项目页面查看".into(),
                UiLocale::ZhTw | UiLocale::ZhHk => "此修改版不提供自動更新，請到專案頁面查看".into(),
                UiLocale::EnUs => {
                    "This modified build has no automatic updates; see the project page".into()
                }
            },
            Self::Checking => match locale {
                UiLocale::ZhCn => "正在检查 GitHub 最新版本…".into(),
                UiLocale::ZhTw | UiLocale::ZhHk => "正在檢查 GitHub 最新版本…".into(),
                UiLocale::EnUs => "Checking GitHub Releases…".into(),
            },
            Self::UpToDate { checked_version } => match locale {
                UiLocale::ZhCn => format!("已是最新版本 (v{checked_version})"),
                UiLocale::ZhTw | UiLocale::ZhHk => format!("已是最新版本 (v{checked_version})"),
                UiLocale::EnUs => format!("Up to date (v{checked_version})"),
            },
            Self::Available(u) => match locale {
                UiLocale::ZhCn => format!("发现新版本 {}（当前 v{CURRENT_VERSION}）", u.tag),
                UiLocale::ZhTw | UiLocale::ZhHk => {
                    format!("發現新版本 {}（目前 v{CURRENT_VERSION}）", u.tag)
                }
                UiLocale::EnUs => format!("Update available: {} (current v{CURRENT_VERSION})", u.tag),
            },
            Self::Downloading { update, percent } => match locale {
                UiLocale::ZhCn => format!("正在下载 {} ({percent}%)…", update.tag),
                UiLocale::ZhTw | UiLocale::ZhHk => format!("正在下載 {} ({percent}%)…", update.tag),
                UiLocale::EnUs => format!("Downloading {} ({percent}%)…", update.tag),
            },
            Self::Verifying { update } => match locale {
                UiLocale::ZhCn => format!("正在校验 {} 安装包完整性…", update.tag),
                UiLocale::ZhTw | UiLocale::ZhHk => format!("正在驗證 {} 安裝檔完整性…", update.tag),
                UiLocale::EnUs => format!("Verifying {} package integrity…", update.tag),
            },
            Self::Installing { version, .. } => match locale {
                UiLocale::ZhCn => format!("正在启动 v{version} 更新程序，稍后自动重启…"),
                UiLocale::ZhTw | UiLocale::ZhHk => format!("正在啟動 v{version} 更新程式，稍後自動重啟…"),
                UiLocale::EnUs => format!("Launching v{version} updater, restarting shortly…"),
            },
            Self::Error { message, .. } => match locale {
                UiLocale::ZhCn => format!("更新检查失败：{message}"),
                UiLocale::ZhTw | UiLocale::ZhHk => format!("更新檢查失敗：{message}"),
                UiLocale::EnUs => format!("Update error: {message}"),
            },
        }
    }
}

/// Validates a canonical 64-character hexadecimal SHA-256 string.
pub fn is_valid_sha256_hex(raw: &str) -> bool {
    let trimmed = raw.trim();
    trimmed.len() == 64 && trimmed.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Parses a `SHA256SUMS.txt` file into `(filename, lowercase_sha256)` pairs.
pub fn parse_sha256sums(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(hash) = parts.next() else { continue };
        let Some(name) = parts.next() else { continue };
        let clean_name = name.trim_start_matches('*');
        if is_valid_sha256_hex(hash) && !clean_name.is_empty() {
            out.push((clean_name.to_owned(), hash.to_ascii_lowercase()));
        }
    }
    out
}

#[derive(Deserialize)]
struct GhReleasePayload {
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    published_at: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhReleaseAsset>,
}

#[derive(Deserialize)]
struct GhReleaseAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

/// Parses GitHub Releases `/releases/latest` API JSON into a [`ReleaseManifest`] plus an optional
/// `SHA256SUMS.txt` download URL for fallback integrity verification.
pub fn parse_github_release_api_json(
    json: &str,
) -> Result<(ReleaseManifest, Option<String>), String> {
    let payload: GhReleasePayload =
        serde_json::from_str(json).map_err(|e| format!("GitHub API JSON parse failed: {e}"))?;
    if payload.draft || payload.prerelease {
        return Err("latest release is draft or prerelease".into());
    }
    let semver = SemVer::parse(&payload.tag_name)
        .ok_or_else(|| format!("invalid tag_name `{}`", payload.tag_name))?;

    let find_asset = |pred: fn(&str) -> bool| -> Option<ReleaseAsset> {
        payload.assets.iter().find(|a| pred(&a.name)).map(|a| ReleaseAsset {
            filename: a.name.clone(),
            latest_filename: String::new(),
            url: a.browser_download_url.clone(),
            sha256: String::new(),
            size_bytes: a.size,
        })
    };

    let installer = find_asset(|n| n.ends_with("-x64-Setup.exe") && n.contains("-v"))
        .or_else(|| find_asset(|n| n.ends_with("-x64-Setup.exe")));
    let portable = find_asset(|n| n.ends_with("-x64-portable.zip") && n.contains("-v"))
        .or_else(|| find_asset(|n| n.ends_with("-x64-portable.zip")));
    let sums_url = payload
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt"))
        .map(|a| a.browser_download_url.clone());

    let manifest = ReleaseManifest {
        schema_version: 1,
        version: semver.to_string(),
        tag: payload.tag_name,
        published_at: payload.published_at,
        release_url: payload.html_url,
        notes: payload.body,
        installer,
        portable,
    };
    Ok((manifest, sums_url))
}
