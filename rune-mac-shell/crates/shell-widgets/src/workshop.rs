//! Local DIY widget management & community Workshop discovery, security inspection, and install.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use shell_widget_ir::{WidgetCompileError, WidgetManifest};
use ureq::config::Config;
use ureq::http::Uri;

use crate::builtins::builtin_widgets;
use crate::compiler::compile_widget_source;
use crate::host::is_ssrf_blocked_ip;
use crate::manifest::is_valid_allow_domain;
use crate::workshop_templates::{
    WorkshopCatalogEntry, WorkshopTemplateKind, bundled_workshop_catalog,
};

/// Default community Workshop registry hosted in the official NanoDock repository.
pub const DEFAULT_WORKSHOP_REGISTRY_URL: &str =
    "https://raw.githubusercontent.com/DimoADE/NanoDock/main/docs/widget-workshop/registry.json";

const MAX_WORKSHOP_FETCH_BYTES: usize = 128 * 1024;
const MAX_LOCAL_SCRIPT_BYTES: u64 = 256 * 1024;
const WORKSHOP_HTTP_TIMEOUT_SECS: u64 = 8;

/// Discovered user-authored `.rn` widget on disk under `%APPDATA%\rune-mac-shell\widgets\`.
#[derive(Clone, Debug)]
pub struct CustomWidgetDiskEntry {
    pub widget_id: String,
    pub script_path: PathBuf,
    pub manifest: Option<WidgetManifest>,
    pub compile_errors: Vec<WidgetCompileError>,
}

/// Security & metadata audit summary shown to the user before installing a third-party `.rn` widget.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkshopSecurityReport {
    pub widget_id: String,
    pub manifest: WidgetManifest,
    pub requests_network: bool,
    pub requests_storage: bool,
    pub requests_clipboard: bool,
    pub source_bytes: usize,
}

#[derive(Debug, Deserialize, Serialize)]
struct RemoteRegistryEnvelope {
    #[serde(default)]
    schema_version: u32,
    #[serde(default)]
    widgets: Vec<WorkshopCatalogEntry>,
}

/// Returns `true` when `widget_id` matches one of the built-in widget identifiers.
pub fn is_builtin_widget_id(widget_id: &str) -> bool {
    let key = widget_id.trim().trim_end_matches(".rn");
    builtin_widgets().iter().any(|spec| spec.id == key)
}

/// Validates and normalizes a custom widget ID (`[a-z][a-z0-9_-]{1,47}`), rejecting path traversal
/// and collisions with built-in widget IDs.
pub fn validate_custom_widget_id(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches(".rn").to_ascii_lowercase();
    if trimmed.len() < 2 || trimmed.len() > 48 {
        return Err("小组件 ID 长度须为 2-48 个字符 (Widget ID must be 2-48 chars)".into());
    }
    if trimmed.contains('/') || trimmed.contains('\\') || trimmed.contains("..") {
        return Err("小组件 ID 不能包含路径字符 (Invalid path characters in widget ID)".into());
    }
    let mut chars = trimmed.chars();
    let Some(first) = chars.next() else {
        return Err("小组件 ID 不能为空 (Empty widget ID)".into());
    };
    if !first.is_ascii_lowercase() {
        return Err("小组件 ID 必须以小写英文字母开头 (ID must start with a-z)".into());
    }
    if !chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-') {
        return Err("小组件 ID 仅支持小写字母、数字、下划线和短横线 (Only a-z, 0-9, _, -)".into());
    }
    if is_builtin_widget_id(&trimmed) {
        return Err(format!(
            "ID `{trimmed}` 与内置小组件重名，请更换其他名称 (Conflicts with built-in widget)"
        ));
    }
    Ok(trimmed)
}

/// Scans `scripts_dir` for user-authored `.rn` widgets (excluding built-in seeded scripts) and
/// compiles each in the isolated sandbox to extract its [`WidgetManifest`] or syntax diagnostics.
pub fn scan_custom_widgets(scripts_dir: &Path) -> Vec<CustomWidgetDiskEntry> {
    let Ok(read_dir) = fs::read_dir(scripts_dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = read_dir
        .filter_map(|res| res.ok().map(|e| e.path()))
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("rn"))
        })
        .collect();
    paths.sort();

    let mut out = Vec::new();
    for path in paths {
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if is_builtin_widget_id(stem) {
            continue;
        }
        let Ok(widget_id) = validate_custom_widget_id(stem) else {
            continue;
        };
        let meta_len = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        if meta_len > MAX_LOCAL_SCRIPT_BYTES {
            out.push(CustomWidgetDiskEntry {
                widget_id,
                script_path: path.clone(),
                manifest: None,
                compile_errors: vec![WidgetCompileError {
                    file: path.display().to_string(),
                    line: 1,
                    col: 1,
                    message: "脚本文件超过 256 KiB 安全上限".into(),
                    snippet_lines: Vec::new(),
                }],
            });
            continue;
        }
        let Ok(src) = fs::read_to_string(&path) else {
            continue;
        };
        let fname = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&widget_id);
        match compile_widget_source(fname, &widget_id, &src, false, None) {
            Ok(compiled) => out.push(CustomWidgetDiskEntry {
                widget_id,
                script_path: path,
                manifest: Some((*compiled.manifest).clone()),
                compile_errors: Vec::new(),
            }),
            Err(errors) => out.push(CustomWidgetDiskEntry {
                widget_id,
                script_path: path,
                manifest: None,
                compile_errors: errors,
            }),
        }
    }
    out
}

/// Compiles `source` in the isolated sandbox and extracts its declared permissions and domains
/// for pre-install security review without writing anything to disk.
pub fn inspect_widget_source(
    source: &str,
    preferred_id: &str,
) -> Result<WorkshopSecurityReport, Vec<WidgetCompileError>> {
    if source.len() > MAX_LOCAL_SCRIPT_BYTES as usize {
        return Err(vec![WidgetCompileError {
            file: format!("{preferred_id}.rn"),
            line: 1,
            col: 1,
            message: "脚本体积超过 256 KiB 上限".into(),
            snippet_lines: Vec::new(),
        }]);
    }
    let fallback_id = validate_custom_widget_id(preferred_id).unwrap_or_else(|_| "diy_widget".into());
    let compiled = compile_widget_source(&format!("{fallback_id}.rn"), &fallback_id, source, false, None)?;
    let manifest = (*compiled.manifest).clone();
    let effective_id = validate_custom_widget_id(&manifest.id).unwrap_or(fallback_id);
    let requests_network = manifest.permissions.iter().any(|p| p == "net.http");
    let requests_storage = manifest.permissions.iter().any(|p| p == "storage.kv");
    let requests_clipboard = manifest.permissions.iter().any(|p| p == "clipboard.summary");
    Ok(WorkshopSecurityReport {
        widget_id: effective_id,
        manifest,
        requests_network,
        requests_storage,
        requests_clipboard,
        source_bytes: source.len(),
    })
}

/// Generates a new starter DIY `.rn` widget file inside `scripts_dir` (auto-suffixing if needed
/// when `requested_id` already exists).
pub fn create_starter_widget(
    scripts_dir: &Path,
    kind: WorkshopTemplateKind,
    requested_id: Option<&str>,
    display_name: Option<&str>,
) -> Result<CustomWidgetDiskEntry, String> {
    fs::create_dir_all(scripts_dir).map_err(|e| format!("无法创建脚本目录: {e}"))?;
    let base_raw = requested_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| kind.default_id());
    let base_id = validate_custom_widget_id(base_raw)?;
    let mut final_id = base_id.clone();
    let mut suffix = 2u32;
    while scripts_dir.join(format!("{final_id}.rn")).exists() {
        final_id = format!("{base_id}_{suffix}");
        suffix += 1;
        if suffix > 99 {
            return Err("同类 DIY 模板数量过多，请先指定唯一 ID".into());
        }
    }
    let label = display_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| kind.label_zh());
    let src = kind.render_source(&final_id, label);
    install_widget_source(scripts_dir, &src, Some(&final_id), false)
}

/// Validates, compiles, and atomically writes `source` into `scripts_dir/<id>.rn`.
pub fn install_widget_source(
    scripts_dir: &Path,
    source: &str,
    preferred_id: Option<&str>,
    overwrite: bool,
) -> Result<CustomWidgetDiskEntry, String> {
    fs::create_dir_all(scripts_dir).map_err(|e| format!("无法创建脚本目录: {e}"))?;
    let hint = preferred_id.unwrap_or("diy_widget");
    let report = inspect_widget_source(source, hint).map_err(|errs| {
        errs.first()
            .map(|e| format!("脚本校验失败 (L{}:{}): {}", e.line, e.col, e.message))
            .unwrap_or_else(|| "脚本校验失败".into())
    })?;
    let widget_id = if let Some(pref) = preferred_id.filter(|s| !s.trim().is_empty()) {
        validate_custom_widget_id(pref)?
    } else {
        validate_custom_widget_id(&report.widget_id)?
    };
    let dest = scripts_dir.join(format!("{widget_id}.rn"));
    if dest.exists() && !overwrite {
        return Err(format!("自定义小组件 `{widget_id}` 已存在"));
    }
    let tmp = scripts_dir.join(format!(".{widget_id}.rn.tmp"));
    fs::write(&tmp, source.as_bytes()).map_err(|e| format!("写入脚本失败: {e}"))?;
    if dest.exists() {
        let _ = fs::remove_file(&dest);
    }
    fs::rename(&tmp, &dest).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("保存脚本失败: {e}")
    })?;
    Ok(CustomWidgetDiskEntry {
        widget_id,
        script_path: dest,
        manifest: Some(report.manifest),
        compile_errors: Vec::new(),
    })
}

/// Imports a local `.rn` file path from disk after sandbox validation.
pub fn import_widget_file(
    scripts_dir: &Path,
    source_file: &Path,
    overwrite: bool,
) -> Result<CustomWidgetDiskEntry, String> {
    if !source_file.is_file() {
        return Err("所选文件不存在".into());
    }
    let meta = fs::metadata(source_file).map_err(|e| format!("无法读取文件信息: {e}"))?;
    if meta.len() > MAX_LOCAL_SCRIPT_BYTES {
        return Err("脚本文件超过 256 KiB 安全上限".into());
    }
    let src = fs::read_to_string(source_file).map_err(|e| format!("读取 .rn 脚本失败: {e}"))?;
    let stem = source_file
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty());
    install_widget_source(scripts_dir, &src, stem, overwrite)
}

/// Safely deletes a user-authored custom widget script (never deletes built-in widgets).
pub fn delete_custom_widget(scripts_dir: &Path, widget_id: &str) -> Result<(), String> {
    let clean_id = validate_custom_widget_id(widget_id)?;
    let path = scripts_dir.join(format!("{clean_id}.rn"));
    if !path.exists() {
        return Err(format!("未找到自定义脚本 `{clean_id}.rn`"));
    }
    fs::remove_file(&path).map_err(|e| format!("删除脚本失败: {e}"))
}

/// Fetches a remote HTTPS Workshop `registry.json`, falling back to [`bundled_workshop_catalog`]
/// when the network is unavailable so offline users still get curated samples.
pub fn fetch_workshop_registry(url: &str) -> (Vec<WorkshopCatalogEntry>, Option<String>) {
    match fetch_https_text(url) {
        Ok(body) => match serde_json::from_str::<RemoteRegistryEnvelope>(&body) {
            Ok(env) if !env.widgets.is_empty() => (env.widgets, None),
            Ok(_) => (
                bundled_workshop_catalog(),
                Some("远端清单为空，已加载离线精选模板".into()),
            ),
            Err(err) => (
                bundled_workshop_catalog(),
                Some(format!("解析清单失败，已回退离线精选: {err}")),
            ),
        },
        Err(err) => (
            bundled_workshop_catalog(),
            Some(format!("离线模式（{err}），已加载精选模板")),
        ),
    }
}

/// Fetches a `.rn` widget source from a validated public HTTPS URL with SSRF & size guards.
pub fn fetch_workshop_script(url: &str) -> Result<String, String> {
    fetch_https_text(url)
}

fn fetch_https_text(raw_url: &str) -> Result<String, String> {
    let trimmed = raw_url.trim();
    let uri: Uri = trimmed
        .parse()
        .map_err(|_| "URL 格式无效，仅支持标准 https:// 链接".to_string())?;
    if uri.scheme_str() != Some("https") {
        return Err("仅允许 HTTPS 安全链接".into());
    }
    let host = uri
        .host()
        .ok_or_else(|| "URL 缺少有效域名".to_string())?
        .to_ascii_lowercase();
    if !is_valid_allow_domain(&host) {
        return Err(format!("域名 `{host}` 未通过安全校验"));
    }
    let port = uri.port_u16().unwrap_or(443);
    if let Ok(addrs) = std::net::ToSocketAddrs::to_socket_addrs(&(host.as_str(), port)) {
        for addr in addrs {
            if is_ssrf_blocked_ip(addr.ip()) {
                return Err("拒绝访问内网或本地回环地址".into());
            }
        }
    }
    let config = Config::builder()
        .timeout_global(Some(Duration::from_secs(WORKSHOP_HTTP_TIMEOUT_SECS)))
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .provider(ureq::tls::TlsProvider::NativeTls)
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .build();
    let agent: ureq::Agent = config.into();
    let resp = agent
        .get(trimmed)
        .header("User-Agent", "NanoDock-Workshop/1.0")
        .call()
        .map_err(|e| format!("网络请求失败: {e}"))?;
    let mut reader = resp.into_body().into_reader().take((MAX_WORKSHOP_FETCH_BYTES + 1) as u64);
    let mut buf = Vec::new();
    reader
        .read_to_end(&mut buf)
        .map_err(|e| format!("读取响应失败: {e}"))?;
    if buf.len() > MAX_WORKSHOP_FETCH_BYTES {
        return Err("远端文件超过 128 KiB 安全上限".into());
    }
    String::from_utf8(buf).map_err(|_| "远端内容不是有效的 UTF-8 文本".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::{HostLogBuffer, HostTelemetrySnapshot, SwrNetService, WidgetKvStore};
    use crate::sandbox::{SandboxEvalRequest, eval_widget_sandboxed};
    use shell_widget_ir::WidgetSize;
    use std::collections::BTreeMap;
    use std::sync::Arc;

    #[test]
    fn validate_custom_id_rejects_traversal_and_builtins() {
        assert!(validate_custom_widget_id("../evil").is_err());
        assert!(validate_custom_widget_id("clock_calendar").is_err());
        assert!(validate_custom_widget_id("123bad").is_err());
        assert_eq!(validate_custom_widget_id("My_Card.rn").unwrap(), "my_card");
    }

    #[test]
    fn starter_templates_compile_and_eval_in_sandbox() {
        for kind in WorkshopTemplateKind::ALL {
            let src = kind.render_source(kind.default_id(), kind.label_zh());
            let report = inspect_widget_source(&src, kind.default_id()).expect("valid starter");
            assert_eq!(report.widget_id, kind.default_id());
            let compiled = compile_widget_source(
                &format!("{}.rn", kind.default_id()),
                kind.default_id(),
                &src,
                false,
                None,
            )
            .expect("compile starter");
            let res = eval_widget_sandboxed(SandboxEvalRequest {
                compiled: &compiled,
                instance_id: 777,
                generation: 1,
                size: WidgetSize::Small,
                dev_mode: false,
                stress_once: None,
                telemetry: Arc::new(HostTelemetrySnapshot::default()),
                settings: Arc::new(BTreeMap::new()),
                kv_store: Arc::new(WidgetKvStore::in_memory()),
                net_service: Arc::new(SwrNetService::new_headless()),
                logs: HostLogBuffer::new(false),
                action_slot: None,
            });
            assert!(res.tree.is_some(), "starter {:?} produced no tree", kind);
        }
    }

    #[test]
    fn create_scan_and_delete_custom_widget_roundtrip() {
        let dir = std::env::temp_dir().join(format!(
            "nanodock_workshop_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let created = create_starter_widget(&dir, WorkshopTemplateKind::Counter, None, None)
            .expect("create starter");
        assert_eq!(created.widget_id, "diy_habit_counter");
        let found = scan_custom_widgets(&dir);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].widget_id, "diy_habit_counter");
        assert!(found[0].manifest.is_some());

        delete_custom_widget(&dir, &created.widget_id).expect("delete custom");
        assert!(scan_custom_widgets(&dir).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn inspect_rejects_disallowed_permission_and_non_https_fetch() {
        let bad = r#"
            pub fn manifest() {
                #{ id: "bad_w", name: "Bad", permissions: ["shell.exec"] }
            }
            pub fn render(_ctx) { ::ui::tree(::ui::glass_bg(), 60, 0.5, ::ui::text("t","x","body",12.0,"primary")) }
        "#;
        assert!(inspect_widget_source(bad, "bad_w").is_err());
        assert!(fetch_workshop_script("http://127.0.0.1/a.rn").is_err());
        assert!(fetch_workshop_script("https://localhost/a.rn").is_err());
    }
}
