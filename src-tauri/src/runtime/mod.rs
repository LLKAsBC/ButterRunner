use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bzip2::read::BzDecoder;
use flate2::read::GzDecoder;
use futures_util::StreamExt;
use reqwest::{Client, Proxy};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256, Sha512};
use tar::Archive;
use tauri::{AppHandle, Emitter};
use walkdir::WalkDir;
use zip::ZipArchive;

use crate::db::{now_unix, AppSettings, Database, InstalledRuntime, ProxyMode};
use crate::error::{AppError, AppResult};
use crate::paths::AppPaths;

const USER_AGENT: &str = "ButterRunner/1.0.0 (+https://github.com/LLKAsBC/ButterRunner)";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteRuntimeInfo {
    pub id: String,
    pub kind: String, // "umu" | "proton" | "font" | "nwjs" | "easyrpg" | "mkxp_z" | "renpy"
    pub name: String,
    pub version: String,
    pub description: String,
    pub asset_name: String,
    pub download_url: String,
    pub checksum_url: Option<String>,
    pub checksum_kind: Option<String>, // "sha256" | "sha512"
    pub expected_digest: Option<String>,
    pub size_bytes: u64,
    pub published_at: Option<String>,
    pub installed: bool,
    pub is_default: bool,
    pub upstream_verified: bool,
    #[serde(default)]
    pub manual_only: bool,
    #[serde(default)]
    pub manual_guide_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RuntimeProgressEvent {
    pub runtime_id: String,
    pub phase: String, // "downloading" | "verifying" | "extracting" | "completed" | "failed"
    pub message: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub speed_bytes_per_sec: u64,
}

#[derive(Clone, Default)]
pub struct RuntimeManager {
    catalog_cache: Arc<Mutex<HashMap<String, RemoteRuntimeInfo>>>,
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
    digest: Option<String>,
}

#[derive(Debug, Deserialize)]
struct NwjsVersionsIndex {
    stable: Option<String>,
    latest: Option<String>,
    #[serde(default)]
    versions: Vec<NwjsVersionEntry>,
}

#[derive(Debug, Deserialize)]
struct NwjsVersionEntry {
    version: String,
    #[serde(default)]
    files: Vec<String>,
}

impl RuntimeManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn build_http_client(settings: &AppSettings) -> AppResult<Client> {
        let mut builder = Client::builder()
            .user_agent(USER_AGENT)
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(60 * 30));

        match settings.proxy_mode {
            ProxyMode::Direct => {
                builder = builder.no_proxy();
            }
            ProxyMode::System => {
                // reqwest honors HTTP_PROXY / HTTPS_PROXY / ALL_PROXY by default.
            }
            ProxyMode::Custom => {
                let url = settings.proxy_url.trim();
                if !url.is_empty() {
                    let proxy = Proxy::all(url).map_err(|e| {
                        AppError::InvalidInput(format!("代理地址格式无效 ({}): {}", url, e))
                    })?;
                    builder = builder.proxy(proxy);
                }
            }
        }

        builder.build().map_err(Into::into)
    }

    pub async fn list_available_runtimes(
        &self,
        db: &Database,
    ) -> AppResult<Vec<RemoteRuntimeInfo>> {
        let settings = db.get_app_settings()?;
        let client = Self::build_http_client(&settings)?;
        let installed_list = db.list_runtimes()?;
        let installed_map: HashMap<String, InstalledRuntime> = installed_list
            .into_iter()
            .map(|r| (r.id.clone(), r))
            .collect();

        let mut results = Vec::new();
        let mut errors = Vec::new();

        match fetch_umu_releases(&client, &installed_map).await {
            Ok(mut items) => results.append(&mut items),
            Err(e) => errors.push(format!("umu-launcher: {}", e)),
        }
        match fetch_ge_proton_releases(&client, &installed_map).await {
            Ok(mut items) => results.append(&mut items),
            Err(e) => errors.push(format!("GE-Proton: {}", e)),
        }
        match fetch_noto_cjk_releases(&client, &installed_map).await {
            Ok(mut items) => results.append(&mut items),
            Err(e) => errors.push(format!("Noto Sans CJK: {}", e)),
        }
        match fetch_nwjs_releases(&client, &installed_map).await {
            Ok(mut items) => results.append(&mut items),
            Err(e) => errors.push(format!("NW.js: {}", e)),
        }
        match fetch_easyrpg_releases(&client, &installed_map).await {
            Ok(mut items) => results.append(&mut items),
            Err(e) => errors.push(format!("EasyRPG Player: {}", e)),
        }
        match fetch_renpy_releases(&client, &installed_map).await {
            Ok(mut items) => results.append(&mut items),
            Err(e) => errors.push(format!("Ren'Py SDK: {}", e)),
        }
        match fetch_llama_server_releases(&client, &installed_map).await {
            Ok(mut items) => results.append(&mut items),
            Err(e) => errors.push(format!("llama-server: {}", e)),
        }
        match fetch_onnxruntime_releases(&client, &installed_map).await {
            Ok(mut items) => results.append(&mut items),
            Err(e) => errors.push(format!("ONNX Runtime: {}", e)),
        }
        results.extend(builtin_llm_model_entries(&installed_map));
        results.extend(builtin_mt_model_entries(&installed_map));
        results.extend(builtin_ocr_model_entries(&installed_map));

        // mkxp-z only distributes Linux binaries via GitHub Actions artifacts (requires login).
        results.push(mkxp_z_manual_entry(&installed_map));

        if results.len() <= 4 && !errors.is_empty() {
            return Err(AppError::Other(format!(
                "无法获取上游组件列表（可在设置中配置代理后重试）: {}",
                errors.join("；")
            )));
        }

        if let Ok(mut cache) = self.catalog_cache.lock() {
            for item in &results {
                cache.insert(item.id.clone(), item.clone());
            }
        }

        Ok(results)
    }

    pub async fn install_runtime(
        &self,
        app: &AppHandle,
        paths: &AppPaths,
        db: &Database,
        runtime_id: &str,
    ) -> AppResult<InstalledRuntime> {
        let info = {
            let cached = self
                .catalog_cache
                .lock()
                .ok()
                .and_then(|c| c.get(runtime_id).cloned());
            match cached {
                Some(i) => i,
                None => {
                    let list = self.list_available_runtimes(db).await?;
                    list.into_iter()
                        .find(|r| r.id == runtime_id)
                        .ok_or_else(|| AppError::NotFound(format!("未找到远程组件: {}", runtime_id)))?
                }
            }
        };

        if info.manual_only {
            return Err(AppError::InvalidInput(format!(
                "{} 上游仅通过需登录的 GitHub Actions 发布，请点击“下载指引”获取后使用“导入本地运行时”。",
                info.name
            )));
        }

        let settings = db.get_app_settings()?;
        let client = Self::build_http_client(&settings)?;

        let emit = |phase: &str, msg: String, downloaded: u64, total: u64, speed: u64| {
            let _ = app.emit(
                "runtime://progress",
                RuntimeProgressEvent {
                    runtime_id: info.id.clone(),
                    phase: phase.to_string(),
                    message: msg,
                    downloaded_bytes: downloaded,
                    total_bytes: total,
                    speed_bytes_per_sec: speed,
                },
            );
        };

        // Special case: multi-file ONNX MT model package (NLLB-200 quantized).
        if info.kind == "mt_model" && info.id == "onnx-mt-nllb-600m-q8" {
            return install_nllb_mt_package(&client, paths, db, &info, &emit).await;
        }
        // Special case: multi-file RapidOCR Japanese PP-OCRv4 model package.
        if info.kind == "ocr_model" && info.id == "ocr-rapidocr-japan-v4" {
            return install_rapidocr_package(&client, paths, db, &info, &emit).await;
        }

        let part_path = paths.downloads_dir.join(format!("{}.part", info.id));
        let final_archive = paths.downloads_dir.join(&info.asset_name);

        emit(
            "downloading",
            format!("正在下载 {}…", info.name),
            0,
            info.size_bytes,
            0,
        );

        let download_res = download_stream(&client, &info, &part_path, &emit).await;
        let downloaded_size = match download_res {
            Ok(sz) => sz,
            Err(e) => {
                let _ = fs::remove_file(&part_path);
                emit("failed", format!("下载失败: {}", e), 0, info.size_bytes, 0);
                return Err(e);
            }
        };

        emit(
            "verifying",
            "正在校验文件完整性…".into(),
            downloaded_size,
            info.size_bytes.max(downloaded_size),
            0,
        );

        let computed_sha256 = match verify_download(&client, &info, &part_path).await {
            Ok(h) => h,
            Err(e) => {
                let _ = fs::remove_file(&part_path);
                emit(
                    "failed",
                    format!("校验失败: {}", e),
                    downloaded_size,
                    info.size_bytes,
                    0,
                );
                return Err(e);
            }
        };

        let _ = fs::rename(&part_path, &final_archive);

        emit(
            "extracting",
            format!("正在安装 {}…", info.name),
            downloaded_size,
            downloaded_size,
            0,
        );

        let target_parent = match info.kind.as_str() {
            "font" => &paths.fonts_dir,
            "llm_model" => &paths.llm_models_dir,
            "mt_model" => &paths.mt_models_dir,
            "ocr_model" => &paths.ocr_models_dir,
            _ => &paths.runtimes_dir,
        };
        let target_dir = target_parent.join(&info.id);
        let staging_dir = target_parent.join(format!(".staging-{}", info.id));
        if staging_dir.exists() {
            let _ = fs::remove_dir_all(&staging_dir);
        }
        fs::create_dir_all(&staging_dir)?;

        let archive_clone = final_archive.clone();
        let staging_clone = staging_dir.clone();
        let asset_name_clone = info.asset_name.clone();
        let kind_clone = info.kind.clone();

        let extract_result = tokio::task::spawn_blocking(move || {
            extract_runtime_archive(&archive_clone, &asset_name_clone, &staging_clone)?;
            mark_runtime_binaries_executable(&kind_clone, &staging_clone)?;
            Ok::<(), AppError>(())
        })
        .await
        .map_err(|e| AppError::Other(format!("解压线程异常: {}", e)))?;

        if let Err(e) = extract_result {
            let _ = fs::remove_dir_all(&staging_dir);
            let _ = fs::remove_file(&final_archive);
            emit(
                "failed",
                format!("安装失败: {}", e),
                downloaded_size,
                downloaded_size,
                0,
            );
            return Err(e);
        }

        // Atomic swap into final target directory
        let backup_dir = target_parent.join(format!(".old-{}", info.id));
        if backup_dir.exists() {
            let _ = fs::remove_dir_all(&backup_dir);
        }
        if target_dir.exists() {
            fs::rename(&target_dir, &backup_dir)?;
        }
        if let Err(e) = fs::rename(&staging_dir, &target_dir) {
            if backup_dir.exists() {
                let _ = fs::rename(&backup_dir, &target_dir);
            }
            let _ = fs::remove_file(&final_archive);
            emit(
                "failed",
                format!("安装切换失败: {}", e),
                downloaded_size,
                downloaded_size,
                0,
            );
            return Err(e.into());
        }
        let _ = fs::remove_dir_all(&backup_dir);
        let _ = fs::remove_file(&final_archive);

        let install_path = resolve_effective_install_path(&info.kind, &target_dir);

        let record = InstalledRuntime {
            id: info.id.clone(),
            kind: info.kind.clone(),
            name: info.name.clone(),
            version: info.version.clone(),
            install_path: install_path.to_string_lossy().to_string(),
            source_url: Some(info.download_url.clone()),
            sha256: Some(computed_sha256),
            size_bytes: downloaded_size as i64,
            is_default: true,
            installed_at: now_unix(),
        };

        db.upsert_runtime(&record)?;
        if info.kind == "font" {
            let _ = db.reset_all_prefix_fonts_linked();
        }

        emit(
            "completed",
            format!("{} 安装完成", info.name),
            downloaded_size,
            downloaded_size,
            0,
        );

        Ok(record)
    }

    pub fn register_local_runtime(
        &self,
        db: &Database,
        kind: &str,
        name: &str,
        version: &str,
        path_str: &str,
    ) -> AppResult<InstalledRuntime> {
        let valid_kinds = [
            "umu",
            "proton",
            "font",
            "nwjs",
            "easyrpg",
            "mkxp_z",
            "renpy",
            "llama_server",
            "llm_model",
            "onnxruntime",
            "mt_model",
            "ocr_model",
        ];
        if !valid_kinds.contains(&kind) {
            return Err(AppError::InvalidInput(format!("不支持的运行时类型: {}", kind)));
        }
        let raw_path = PathBuf::from(path_str.trim());
        if !raw_path.exists() {
            return Err(AppError::NotFound(format!("本地路径不存在: {}", raw_path.display())));
        }

        let effective = if raw_path.is_dir() {
            resolve_effective_install_path(kind, &raw_path)
        } else {
            raw_path.clone()
        };

        if effective.is_file()
            && !matches!(kind, "font" | "proton" | "llm_model" | "onnxruntime" | "mt_model")
        {
            let mut perms = fs::metadata(&effective)?.permissions();
            perms.set_mode(perms.mode() | 0o755);
            let _ = fs::set_permissions(&effective, perms);
        }

        let size_bytes = if raw_path.is_file() {
            fs::metadata(&raw_path).map(|m| m.len() as i64).unwrap_or(0)
        } else {
            0
        };

        let clean_ver = if version.trim().is_empty() {
            "local".to_string()
        } else {
            version.trim().to_string()
        };
        let clean_name = if name.trim().is_empty() {
            format!("{} ({})", kind, clean_ver)
        } else {
            name.trim().to_string()
        };
        let id = format!("{}-local-{}", kind, &uuid::Uuid::new_v4().to_string()[..8]);

        let record = InstalledRuntime {
            id,
            kind: kind.to_string(),
            name: clean_name,
            version: clean_ver,
            install_path: effective.to_string_lossy().to_string(),
            source_url: None,
            sha256: None,
            size_bytes,
            is_default: true,
            installed_at: now_unix(),
        };
        db.upsert_runtime(&record)?;
        if kind == "font" {
            let _ = db.reset_all_prefix_fonts_linked();
        }
        Ok(record)
    }

    pub fn uninstall_runtime(&self, paths: &AppPaths, db: &Database, id: &str) -> AppResult<()> {
        let existing = db
            .delete_runtime(id)?
            .ok_or_else(|| AppError::NotFound(format!("未找到已安装组件: {}", id)))?;

        // Only delete directories managed by ButterRunner; never delete user-imported external paths.
        let parent = match existing.kind.as_str() {
            "font" => &paths.fonts_dir,
            "llm_model" => &paths.llm_models_dir,
            "mt_model" => &paths.mt_models_dir,
            "ocr_model" => &paths.ocr_models_dir,
            _ => &paths.runtimes_dir,
        };
        let root_dir = parent.join(&existing.id);
        if root_dir.exists() && root_dir.starts_with(parent) {
            fs::remove_dir_all(&root_dir)?;
        }
        if existing.kind == "font" {
            let _ = db.reset_all_prefix_fonts_linked();
        }
        Ok(())
    }
}

fn parse_github_digest(digest: &Option<String>) -> Option<(String, String)> {
    let d = digest.as_ref()?.trim();
    if let Some(hex) = d.strip_prefix("sha256:") {
        Some(("sha256".into(), hex.to_ascii_lowercase()))
    } else if let Some(hex) = d.strip_prefix("sha512:") {
        Some(("sha512".into(), hex.to_ascii_lowercase()))
    } else {
        None
    }
}

async fn fetch_umu_releases(
    client: &Client,
    installed: &HashMap<String, InstalledRuntime>,
) -> AppResult<Vec<RemoteRuntimeInfo>> {
    let url = "https://api.github.com/repos/Open-Wine-Components/umu-launcher/releases?per_page=5";
    let releases: Vec<GhRelease> = client.get(url).send().await?.error_for_status()?.json().await?;
    let mut out = Vec::new();
    for rel in releases.into_iter().filter(|r| !r.draft && !r.prerelease) {
        if let Some(asset) = rel.assets.iter().find(|a| a.name.ends_with("-zipapp.tar")) {
            let id = format!("umu-launcher-{}", rel.tag_name);
            let inst = installed.get(&id);
            let (checksum_kind, expected_digest) = match parse_github_digest(&asset.digest) {
                Some((k, h)) => (Some(k), Some(h)),
                None => (None, None),
            };
            let verified = expected_digest.is_some();
            out.push(RemoteRuntimeInfo {
                id,
                kind: "umu".into(),
                name: format!("umu-launcher {}", rel.tag_name),
                version: rel.tag_name.clone(),
                description: "无 Steam 运行 GE-Proton 与 Steam Linux Runtime 容器的核心调度工具".into(),
                asset_name: asset.name.clone(),
                download_url: asset.browser_download_url.clone(),
                checksum_url: None,
                checksum_kind,
                expected_digest,
                size_bytes: asset.size,
                published_at: rel.published_at,
                installed: inst.is_some(),
                is_default: inst.is_some_and(|i| i.is_default),
                upstream_verified: verified,
                manual_only: false,
                manual_guide_url: None,
            });
            break;
        }
    }
    Ok(out)
}

async fn fetch_ge_proton_releases(
    client: &Client,
    installed: &HashMap<String, InstalledRuntime>,
) -> AppResult<Vec<RemoteRuntimeInfo>> {
    let url = "https://api.github.com/repos/GloriousEggroll/proton-ge-custom/releases?per_page=6";
    let releases: Vec<GhRelease> = client.get(url).send().await?.error_for_status()?.json().await?;
    let mut out = Vec::new();
    for rel in releases.into_iter().filter(|r| !r.draft && !r.prerelease) {
        let asset = rel.assets.iter().find(|a| {
            let n = a.name.to_ascii_lowercase();
            n.ends_with(".tar.gz")
                && !n.contains("aarch64")
                && !n.contains("arm64")
                && (n.contains("x86_64") || n == format!("{}.tar.gz", rel.tag_name.to_ascii_lowercase()))
        });
        let Some(asset) = asset else { continue };

        let sha512_asset = rel.assets.iter().find(|a| {
            let n = a.name.to_ascii_lowercase();
            n.ends_with(".sha512sum")
                && !n.contains("aarch64")
                && !n.contains("arm64")
                && (n.contains("x86_64") || !asset.name.to_ascii_lowercase().contains("x86_64"))
        });

        let (checksum_kind, expected_digest) = match parse_github_digest(&asset.digest) {
            Some((k, h)) => (Some(k), Some(h)),
            None => (None, None),
        };
        let verified = sha512_asset.is_some() || expected_digest.is_some();

        let id = rel.tag_name.to_ascii_lowercase();
        let inst = installed.get(&id);
        out.push(RemoteRuntimeInfo {
            id,
            kind: "proton".into(),
            name: rel.tag_name.clone(),
            version: rel.tag_name.clone(),
            description: "社区增强版 Proton 兼容层（含影音解码补丁与视觉小说兼容性优化）".into(),
            asset_name: asset.name.clone(),
            download_url: asset.browser_download_url.clone(),
            checksum_url: sha512_asset.map(|a| a.browser_download_url.clone()),
            checksum_kind: if sha512_asset.is_some() {
                Some("sha512".into())
            } else {
                checksum_kind
            },
            expected_digest,
            size_bytes: asset.size,
            published_at: rel.published_at,
            installed: inst.is_some(),
            is_default: inst.is_some_and(|i| i.is_default),
            upstream_verified: verified,
            manual_only: false,
            manual_guide_url: None,
        });
        if out.len() >= 3 {
            break;
        }
    }
    Ok(out)
}

async fn fetch_noto_cjk_releases(
    client: &Client,
    installed: &HashMap<String, InstalledRuntime>,
) -> AppResult<Vec<RemoteRuntimeInfo>> {
    let url = "https://api.github.com/repos/notofonts/noto-cjk/releases?per_page=10";
    let releases: Vec<GhRelease> = client.get(url).send().await?.error_for_status()?.json().await?;
    let mut out = Vec::new();
    for rel in releases
        .into_iter()
        .filter(|r| !r.draft && !r.prerelease && r.tag_name.starts_with("Sans"))
    {
        let asset = rel
            .assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case("00_NotoSansCJK.ttc.zip"))
            .or_else(|| {
                rel.assets
                    .iter()
                    .find(|a| a.name.contains("NotoSansCJK") && a.name.ends_with(".zip"))
            });
        let Some(asset) = asset else { continue };

        let id = format!("noto-sans-cjk-{}", rel.tag_name.to_ascii_lowercase());
        let inst = installed.get(&id);
        let (checksum_kind, expected_digest) = match parse_github_digest(&asset.digest) {
            Some((k, h)) => (Some(k), Some(h)),
            None => (None, None),
        };
        let verified = expected_digest.is_some();

        out.push(RemoteRuntimeInfo {
            id,
            kind: "font".into(),
            name: format!("Noto Sans CJK ({})", rel.tag_name),
            version: rel.tag_name.clone(),
            description: "开源思源黑体 Super OTC 字库，解决日文/中文游戏方块字与缺字问题".into(),
            asset_name: asset.name.clone(),
            download_url: asset.browser_download_url.clone(),
            checksum_url: None,
            checksum_kind,
            expected_digest,
            size_bytes: asset.size,
            published_at: rel.published_at,
            installed: inst.is_some(),
            is_default: inst.is_some_and(|i| i.is_default),
            upstream_verified: verified,
            manual_only: false,
            manual_guide_url: None,
        });
        break;
    }
    Ok(out)
}

async fn fetch_nwjs_releases(
    client: &Client,
    installed: &HashMap<String, InstalledRuntime>,
) -> AppResult<Vec<RemoteRuntimeInfo>> {
    let idx: NwjsVersionsIndex = client
        .get("https://nwjs.io/versions.json")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let ver = idx
        .stable
        .or(idx.latest)
        .or_else(|| idx.versions.first().map(|v| v.version.clone()))
        .ok_or_else(|| AppError::NotFound("无法从 nwjs.io 获取稳定版本号".into()))?;
    let asset_name = format!("nwjs-{}-linux-x64.tar.gz", ver);
    let download_url = format!("https://dl.nwjs.io/{}/{}", ver, asset_name);
    let checksum_url = format!("https://dl.nwjs.io/{}/SHASUMS256.txt", ver);
    let id = format!("nwjs-{}", ver.trim_start_matches('v'));
    let inst = installed.get(&id);

    Ok(vec![RemoteRuntimeInfo {
        id,
        kind: "nwjs".into(),
        name: format!("NW.js {} (Linux x64)", ver),
        version: ver,
        description: "用于原生直跑无汉化 RPG Maker MV / MZ 游戏（低功耗、秒开）".into(),
        asset_name,
        download_url,
        checksum_url: Some(checksum_url),
        checksum_kind: Some("sha256".into()),
        expected_digest: None,
        size_bytes: 0,
        published_at: None,
        installed: inst.is_some(),
        is_default: inst.is_some_and(|i| i.is_default),
        upstream_verified: true,
        manual_only: false,
        manual_guide_url: None,
    }])
}

async fn fetch_easyrpg_releases(
    client: &Client,
    installed: &HashMap<String, InstalledRuntime>,
) -> AppResult<Vec<RemoteRuntimeInfo>> {
    let url = "https://api.github.com/repos/EasyRPG/Player/releases?per_page=3";
    let releases: Vec<GhRelease> = client.get(url).send().await?.error_for_status()?.json().await?;
    let Some(rel) = releases.into_iter().find(|r| !r.draft && !r.prerelease) else {
        return Ok(Vec::new());
    };
    let tag = rel.tag_name;
    let asset_name = format!("easyrpg-player-{}-anylinux-x86_64.AppImage", tag);
    let download_url = format!("https://easyrpg.org/downloads/player/{}/{}", tag, asset_name);
    let id = format!("easyrpg-{}", tag);
    let inst = installed.get(&id);

    Ok(vec![RemoteRuntimeInfo {
        id,
        kind: "easyrpg".into(),
        name: format!("EasyRPG Player {} (AppImage)", tag),
        version: tag,
        description: "用于原生直跑 RPG Maker 2000 / 2003 游戏（支持编码参数与开源字库）".into(),
        asset_name,
        download_url,
        checksum_url: None,
        checksum_kind: None,
        expected_digest: None,
        size_bytes: 0,
        published_at: rel.published_at,
        installed: inst.is_some(),
        is_default: inst.is_some_and(|i| i.is_default),
        upstream_verified: false,
        manual_only: false,
        manual_guide_url: None,
    }])
}

async fn fetch_renpy_releases(
    client: &Client,
    installed: &HashMap<String, InstalledRuntime>,
) -> AppResult<Vec<RemoteRuntimeInfo>> {
    let url = "https://api.github.com/repos/renpy/renpy/releases?per_page=3";
    let releases: Vec<GhRelease> = client.get(url).send().await?.error_for_status()?.json().await?;
    let mut out = Vec::new();
    for rel in releases.into_iter().filter(|r| !r.draft && !r.prerelease) {
        let asset = rel.assets.iter().find(|a| {
            let n = a.name.to_ascii_lowercase();
            n.ends_with("-sdk.tar.bz2") && !n.contains("sdkarm")
        });
        let Some(asset) = asset else { continue };
        let (checksum_kind, expected_digest) = match parse_github_digest(&asset.digest) {
            Some((k, h)) => (Some(k), Some(h)),
            None => (None, None),
        };
        let verified = expected_digest.is_some();
        let id = format!("renpy-sdk-{}", rel.tag_name.to_ascii_lowercase());
        let inst = installed.get(&id);
        out.push(RemoteRuntimeInfo {
            id,
            kind: "renpy".into(),
            name: format!("Ren'Py SDK {}", rel.tag_name),
            version: rel.tag_name.clone(),
            description: "用于原生直跑未自带 Linux 启动脚本的 Ren'Py 游戏（自带 .sh 的游戏无需下载）".into(),
            asset_name: asset.name.clone(),
            download_url: asset.browser_download_url.clone(),
            checksum_url: None,
            checksum_kind,
            expected_digest,
            size_bytes: asset.size,
            published_at: rel.published_at,
            installed: inst.is_some(),
            is_default: inst.is_some_and(|i| i.is_default),
            upstream_verified: verified,
            manual_only: false,
            manual_guide_url: None,
        });
        break;
    }
    Ok(out)
}

fn mkxp_z_manual_entry(installed: &HashMap<String, InstalledRuntime>) -> RemoteRuntimeInfo {
    let any_installed = installed.values().find(|r| r.kind == "mkxp_z");
    RemoteRuntimeInfo {
        id: "mkxp-z-manual".into(),
        kind: "mkxp_z".into(),
        name: "mkxp-z (Linux x86_64)".into(),
        version: "Actions CI".into(),
        description: "用于原生直跑 RPG Maker XP / VX / VXAce 游戏。上游仅通过需登录 GitHub 的 Actions 发布，下载解压后请点“导入本地运行时”注册。".into(),
        asset_name: "mkxp-z (手动下载)".into(),
        download_url: String::new(),
        checksum_url: None,
        checksum_kind: None,
        expected_digest: None,
        size_bytes: 0,
        published_at: None,
        installed: any_installed.is_some(),
        is_default: any_installed.is_some_and(|i| i.is_default),
        upstream_verified: false,
        manual_only: true,
        manual_guide_url: Some("https://github.com/mkxp-z/mkxp-z/actions?query=branch%3Adev".into()),
    }
}

async fn download_stream<F>(
    client: &Client,
    info: &RemoteRuntimeInfo,
    part_path: &Path,
    emit: &F,
) -> AppResult<u64>
where
    F: Fn(&str, String, u64, u64, u64),
{
    let resp = client
        .get(&info.download_url)
        .send()
        .await?
        .error_for_status()?;
    let total = resp.content_length().unwrap_or(info.size_bytes);
    let mut file = File::create(part_path)?;
    let mut stream = resp.bytes_stream();

    let mut downloaded = 0u64;
    let start = Instant::now();
    let mut last_emit = Instant::now();

    while let Some(chunk) = stream.next().await {
        let bytes = chunk?;
        file.write_all(&bytes)?;
        downloaded = downloaded.saturating_add(bytes.len() as u64);

        if last_emit.elapsed() >= Duration::from_millis(120) {
            let elapsed = start.elapsed().as_secs_f64().max(0.001);
            let speed = (downloaded as f64 / elapsed) as u64;
            emit(
                "downloading",
                format!("正在下载 {}…", info.name),
                downloaded,
                total,
                speed,
            );
            last_emit = Instant::now();
        }
    }
    file.flush()?;
    Ok(downloaded)
}

pub fn parse_checksum_for_asset(sum_text: &str, asset_name: &str) -> Option<String> {
    let lines: Vec<&str> = sum_text.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.is_empty() {
        return None;
    }
    // Single-line checksum files (e.g. GE-Proton `.sha512sum`).
    if lines.len() == 1 {
        return lines[0].split_whitespace().next().map(|s| s.to_ascii_lowercase());
    }
    // Multi-line checksum files (e.g. NW.js `SHASUMS256.txt`): match exact asset filename.
    for line in &lines {
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else { continue };
        let Some(file) = parts.next() else { continue };
        let clean = file.trim_start_matches('*');
        if clean == asset_name || clean.ends_with(&format!("/{}", asset_name)) {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

async fn verify_download(
    client: &Client,
    info: &RemoteRuntimeInfo,
    file_path: &Path,
) -> AppResult<String> {
    let path_clone = file_path.to_path_buf();
    let (sha256_hex, sha512_hex) =
        tokio::task::spawn_blocking(move || -> AppResult<(String, String)> {
            let mut f = File::open(&path_clone)?;
            let mut buf = vec![0u8; 64 * 1024];
            let mut h256 = Sha256::new();
            let mut h512 = Sha512::new();
            loop {
                let n = io::Read::read(&mut f, &mut buf)?;
                if n == 0 {
                    break;
                }
                h256.update(&buf[..n]);
                h512.update(&buf[..n]);
            }
            Ok((hex::encode(h256.finalize()), hex::encode(h512.finalize())))
        })
        .await
        .map_err(|e| AppError::Other(format!("校验线程异常: {}", e)))??;

    if let Some(ref sum_url) = info.checksum_url {
        let sum_text = client
            .get(sum_url)
            .send()
            .await?
            .error_for_status()?
            .text()
            .await?;
        let expected = parse_checksum_for_asset(&sum_text, &info.asset_name)
            .ok_or_else(|| AppError::ChecksumMismatch("未能从上游校验文件中匹配目标文件名".into()))?;
        let is_sha512 = info.checksum_kind.as_deref() == Some("sha512") || expected.len() == 128;
        let actual = if is_sha512 { &sha512_hex } else { &sha256_hex };
        if actual != &expected {
            return Err(AppError::ChecksumMismatch(format!(
                "摘要不匹配：期望 {}…，实际 {}…",
                &expected[..expected.len().min(12)],
                &actual[..actual.len().min(12)]
            )));
        }
    }

    if let (Some(kind), Some(expected)) = (&info.checksum_kind, &info.expected_digest) {
        let expected_lower = expected.to_ascii_lowercase();
        if kind == "sha256" && sha256_hex != expected_lower {
            return Err(AppError::ChecksumMismatch(format!(
                "SHA-256 不匹配：期望 {}…，实际 {}…",
                &expected_lower[..expected_lower.len().min(12)],
                &sha256_hex[..12]
            )));
        } else if kind == "sha512" && info.checksum_url.is_none() && sha512_hex != expected_lower {
            return Err(AppError::ChecksumMismatch(format!(
                "SHA-512 不匹配：期望 {}…，实际 {}…",
                &expected_lower[..expected_lower.len().min(12)],
                &sha512_hex[..12]
            )));
        }
    }

    Ok(sha256_hex)
}

fn extract_runtime_archive(archive_path: &Path, asset_name: &str, dest_dir: &Path) -> AppResult<()> {
    let lower = asset_name.to_ascii_lowercase();
    if lower.ends_with(".appimage") {
        let out = dest_dir.join(asset_name);
        fs::copy(archive_path, &out)?;
        let mut perms = fs::metadata(&out)?.permissions();
        perms.set_mode(perms.mode() | 0o755);
        fs::set_permissions(&out, perms)?;
    } else if lower.ends_with(".gguf") {
        let out = dest_dir.join(asset_name);
        fs::copy(archive_path, &out)?;
    } else if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        let f = File::open(archive_path)?;
        let gz = GzDecoder::new(f);
        let mut ar = Archive::new(gz);
        ar.set_preserve_permissions(true);
        ar.unpack(dest_dir)?;
    } else if lower.ends_with(".tar.bz2") || lower.ends_with(".tbz2") {
        let f = File::open(archive_path)?;
        let bz = BzDecoder::new(f);
        let mut ar = Archive::new(bz);
        ar.set_preserve_permissions(true);
        ar.unpack(dest_dir)?;
    } else if lower.ends_with(".tar") {
        let f = File::open(archive_path)?;
        let mut ar = Archive::new(f);
        ar.set_preserve_permissions(true);
        ar.unpack(dest_dir)?;
    } else if lower.ends_with(".zip") {
        let f = File::open(archive_path)?;
        let mut zip = ZipArchive::new(f)?;
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i)?;
            let Some(rel) = entry.enclosed_name() else {
                return Err(AppError::SecurityViolation("运行时压缩包包含越界路径".into()));
            };
            let out = dest_dir.join(rel);
            if entry.is_dir() {
                fs::create_dir_all(&out)?;
            } else {
                if let Some(p) = out.parent() {
                    fs::create_dir_all(p)?;
                }
                let mut out_f = File::create(&out)?;
                io::copy(&mut entry, &mut out_f)?;
            }
        }
    } else {
        return Err(AppError::InvalidInput(format!(
            "不支持的运行时归档格式: {}",
            asset_name
        )));
    }
    Ok(())
}

fn mark_runtime_binaries_executable(kind: &str, dir: &Path) -> AppResult<()> {
    let target_names: &[&str] = match kind {
        "umu" => &["umu-run"],
        "nwjs" => &["nw"],
        "renpy" => &["renpy.sh"],
        "mkxp_z" => &["mkxp-z", "mkxp-z.x86_64", "mkxp-z-linux"],
        "easyrpg" => &["easyrpg-player"],
        "llama_server" => &["llama-server", "llama-cli"],
        _ => return Ok(()),
    };
    for entry in WalkDir::new(dir).max_depth(4).into_iter().flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy();
        let lower = name.to_ascii_lowercase();
        if target_names.iter().any(|t| *t == lower) || lower.ends_with(".appimage") {
            let mut perms = fs::metadata(entry.path())?.permissions();
            perms.set_mode(perms.mode() | 0o755);
            fs::set_permissions(entry.path(), perms)?;
        }
    }
    Ok(())
}

fn resolve_effective_install_path(kind: &str, target_dir: &Path) -> PathBuf {
    match kind {
        "umu" => find_first_matching_file(target_dir, 4, |n| n == "umu-run")
            .unwrap_or_else(|| target_dir.to_path_buf()),
        "proton" => find_first_matching_file(target_dir, 3, |n| n == "proton")
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| target_dir.to_path_buf()),
        "nwjs" => find_first_matching_file(target_dir, 3, |n| n == "nw")
            .unwrap_or_else(|| target_dir.to_path_buf()),
        "easyrpg" => find_first_matching_file(target_dir, 3, |n| {
            let l = n.to_ascii_lowercase();
            l == "easyrpg-player" || l.ends_with(".appimage")
        })
        .unwrap_or_else(|| target_dir.to_path_buf()),
        "renpy" => find_first_matching_file(target_dir, 3, |n| n == "renpy.sh")
            .unwrap_or_else(|| target_dir.to_path_buf()),
        "mkxp_z" => find_first_matching_file(target_dir, 3, |n| {
            let l = n.to_ascii_lowercase();
            l == "mkxp-z" || l.starts_with("mkxp-z.") || l.starts_with("mkxp-z-")
        })
        .unwrap_or_else(|| target_dir.to_path_buf()),
        "llama_server" => find_first_matching_file(target_dir, 3, |n| n == "llama-server")
            .unwrap_or_else(|| target_dir.to_path_buf()),
        "onnxruntime" => find_first_matching_file(target_dir, 3, |n| {
            n == "libonnxruntime.so" || n.starts_with("libonnxruntime.so.")
        })
        .unwrap_or_else(|| target_dir.to_path_buf()),
        "llm_model" => find_first_matching_file(target_dir, 2, |n| {
            n.to_ascii_lowercase().ends_with(".gguf")
        })
        .unwrap_or_else(|| target_dir.to_path_buf()),
        _ => target_dir.to_path_buf(),
    }
}

fn find_first_matching_file<F>(dir: &Path, max_depth: usize, pred: F) -> Option<PathBuf>
where
    F: Fn(&str) -> bool,
{
    for entry in WalkDir::new(dir).max_depth(max_depth).into_iter().flatten() {
        if entry.file_type().is_file() {
            let name = entry.file_name().to_string_lossy();
            if pred(&name) {
                return Some(entry.path().to_path_buf());
            }
        }
    }
    None
}

async fn fetch_llama_server_releases(
    client: &Client,
    installed: &HashMap<String, InstalledRuntime>,
) -> AppResult<Vec<RemoteRuntimeInfo>> {
    let url = "https://api.github.com/repos/ggml-org/llama.cpp/releases?per_page=8";
    let releases: Vec<GhRelease> = client.get(url).send().await?.error_for_status()?.json().await?;
    let mut out = Vec::new();
    for rel in releases
        .into_iter()
        .filter(|r| !r.draft && r.tag_name.starts_with('b'))
    {
        let cpu_name = format!("llama-{}-bin-ubuntu-x64.tar.gz", rel.tag_name);
        let vk_name = format!("llama-{}-bin-ubuntu-vulkan-x64.tar.gz", rel.tag_name);
        let cpu_asset = rel.assets.iter().find(|a| a.name == cpu_name);
        let vk_asset = rel.assets.iter().find(|a| a.name == vk_name);
        if cpu_asset.is_none() && vk_asset.is_none() {
            continue;
        }
        if let Some(asset) = cpu_asset {
            let id = format!("llama-server-cpu-{}", rel.tag_name);
            let inst = installed.get(&id);
            let (checksum_kind, expected_digest) = match parse_github_digest(&asset.digest) {
                Some((k, h)) => (Some(k), Some(h)),
                None => (None, None),
            };
            let verified = expected_digest.is_some();
            out.push(RemoteRuntimeInfo {
                id,
                kind: "llama_server".into(),
                name: format!("llama-server {} (纯 CPU · 0 显存)", rel.tag_name),
                version: rel.tag_name.clone(),
                description: "路线 A 本地迷你大模型服务引擎（纯 CPU 运行，不与 3D 游戏争抢显存）".into(),
                asset_name: asset.name.clone(),
                download_url: asset.browser_download_url.clone(),
                checksum_url: None,
                checksum_kind,
                expected_digest,
                size_bytes: asset.size,
                published_at: rel.published_at.clone(),
                installed: inst.is_some(),
                is_default: inst.is_some_and(|i| i.is_default),
                upstream_verified: verified,
                manual_only: false,
                manual_guide_url: None,
            });
        }
        if let Some(asset) = vk_asset {
            let id = format!("llama-server-vulkan-{}", rel.tag_name);
            let inst = installed.get(&id);
            let (checksum_kind, expected_digest) = match parse_github_digest(&asset.digest) {
                Some((k, h)) => (Some(k), Some(h)),
                None => (None, None),
            };
            let verified = expected_digest.is_some();
            out.push(RemoteRuntimeInfo {
                id,
                kind: "llama_server".into(),
                name: format!("llama-server {} (Vulkan GPU 通用加速)", rel.tag_name),
                version: rel.tag_name.clone(),
                description: "路线 A 本地迷你大模型服务引擎（支持 Vulkan GPU 加速，适合 2D 游戏高速翻译）".into(),
                asset_name: asset.name.clone(),
                download_url: asset.browser_download_url.clone(),
                checksum_url: None,
                checksum_kind,
                expected_digest,
                size_bytes: asset.size,
                published_at: rel.published_at.clone(),
                installed: inst.is_some(),
                is_default: inst.is_some_and(|i| i.is_default),
                upstream_verified: verified,
                manual_only: false,
                manual_guide_url: None,
            });
        }
        break;
    }
    Ok(out)
}

async fn fetch_onnxruntime_releases(
    client: &Client,
    installed: &HashMap<String, InstalledRuntime>,
) -> AppResult<Vec<RemoteRuntimeInfo>> {
    let url = "https://api.github.com/repos/microsoft/onnxruntime/releases?per_page=10";
    let releases: Vec<GhRelease> = client.get(url).send().await?.error_for_status()?.json().await?;
    let mut out = Vec::new();
    for rel in releases
        .into_iter()
        .filter(|r| !r.draft && !r.prerelease && r.tag_name.starts_with("v1."))
    {
        let ver = rel.tag_name.trim_start_matches('v');
        let target_name = format!("onnxruntime-linux-x64-{}.tgz", ver);
        let Some(asset) = rel.assets.iter().find(|a| a.name == target_name) else {
            continue;
        };
        let id = format!("onnxruntime-cpu-{}", ver);
        let inst = installed.get(&id);
        let (checksum_kind, expected_digest) = match parse_github_digest(&asset.digest) {
            Some((k, h)) => (Some(k), Some(h)),
            None => (None, None),
        };
        let verified = expected_digest.is_some();
        out.push(RemoteRuntimeInfo {
            id,
            kind: "onnxruntime".into(),
            name: format!("ONNX Runtime {} (Linux CPU 动态库)", ver),
            version: ver.to_string(),
            description: "路线 B 离线极速机翻与后续阶段 3B 本地 OCR 共用的纯 CPU 推理库（0 显存）".into(),
            asset_name: asset.name.clone(),
            download_url: asset.browser_download_url.clone(),
            checksum_url: None,
            checksum_kind,
            expected_digest,
            size_bytes: asset.size,
            published_at: rel.published_at,
            installed: inst.is_some(),
            is_default: inst.is_some_and(|i| i.is_default),
            upstream_verified: verified,
            manual_only: false,
            manual_guide_url: None,
        });
        break;
    }
    Ok(out)
}

fn builtin_llm_model_entries(installed: &HashMap<String, InstalledRuntime>) -> Vec<RemoteRuntimeInfo> {
    let items = [
        (
            "gguf-qwen25-05b-q4",
            "Qwen2.5-0.5B-Instruct (Q4_K_M · 超快轻量)",
            "qwen2.5-0.5b-instruct-q4_k_m.gguf",
            "https://huggingface.co/Qwen/Qwen2.5-0.5B-Instruct-GGUF/resolve/main/qwen2.5-0.5b-instruct-q4_k_m.gguf",
            491_400_032u64,
            "Apache-2.0 · 约 469 MB。纯 CPU 秒级响应，适合配合人名词典快速推剧情（你也可在设置页直接选本机已有 GGUF）。",
        ),
        (
            "gguf-qwen25-15b-q4",
            "Qwen2.5-1.5B-Instruct (Q4_K_M · 均衡推荐)",
            "qwen2.5-1.5b-instruct-q4_k_m.gguf",
            "https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct-GGUF/resolve/main/qwen2.5-1.5b-instruct-q4_k_m.gguf",
            1_117_320_736u64,
            "Apache-2.0 · 约 1.04 GB。兼顾速度与文档解释质量，日译中明显比 0.5B 通顺。",
        ),
    ];
    items
        .into_iter()
        .map(|(id, name, asset, url, size, desc)| {
            let inst = installed.get(id);
            RemoteRuntimeInfo {
                id: id.into(),
                kind: "llm_model".into(),
                name: name.into(),
                version: "Q4_K_M".into(),
                description: desc.into(),
                asset_name: asset.into(),
                download_url: url.into(),
                checksum_url: None,
                checksum_kind: None,
                expected_digest: None,
                size_bytes: size,
                published_at: None,
                installed: inst.is_some(),
                is_default: inst.is_some_and(|i| i.is_default),
                upstream_verified: false,
                manual_only: false,
                manual_guide_url: None,
            }
        })
        .collect()
}

fn builtin_mt_model_entries(installed: &HashMap<String, InstalledRuntime>) -> Vec<RemoteRuntimeInfo> {
    let id = "onnx-mt-nllb-600m-q8";
    let inst = installed.get(id);
    vec![RemoteRuntimeInfo {
        id: id.into(),
        kind: "mt_model".into(),
        name: "NLLB-200-distilled-600M (INT8 ONNX 离线机翻)".into(),
        version: "quantized".into(),
        description: "路线 B 纯 CPU 传统神经网络机翻模型包（日→中 / 英→中直译，共约 870 MB，0 显存占用，需先安装上方 ONNX Runtime）。".into(),
        asset_name: "nllb-200-distilled-600M (4 files)".into(),
        download_url: "https://huggingface.co/Xenova/nllb-200-distilled-600M/resolve/main".into(),
        checksum_url: None,
        checksum_kind: None,
        expected_digest: None,
        size_bytes: 912_000_000,
        published_at: None,
        installed: inst.is_some(),
        is_default: inst.is_some_and(|i| i.is_default),
        upstream_verified: false,
        manual_only: false,
        manual_guide_url: None,
    }]
}

async fn install_nllb_mt_package<F>(
    client: &Client,
    paths: &AppPaths,
    db: &Database,
    info: &RemoteRuntimeInfo,
    emit: &F,
) -> AppResult<InstalledRuntime>
where
    F: Fn(&str, String, u64, u64, u64),
{
    let base_url = info.download_url.trim_end_matches('/');
    let files: &[(&str, &str, u64)] = &[
        ("config.json", "config.json", 873),
        ("tokenizer.json", "tokenizer.json", 17_331_224),
        ("onnx/encoder_model_quantized.onnx", "encoder_model_quantized.onnx", 419_120_483),
        ("onnx/decoder_model_quantized.onnx", "decoder_model_quantized.onnx", 475_505_771),
    ];
    let grand_total: u64 = files.iter().map(|(_, _, sz)| *sz).sum();
    let target_dir = paths.mt_models_dir.join(&info.id);
    let staging_dir = paths.mt_models_dir.join(format!(".staging-{}", info.id));
    if staging_dir.exists() {
        let _ = fs::remove_dir_all(&staging_dir);
    }
    fs::create_dir_all(&staging_dir)?;

    let mut completed_bytes = 0u64;
    let start_all = Instant::now();

    for (remote_rel, local_name, approx_size) in files {
        let file_url = format!("{}/{}", base_url, remote_rel);
        let part_path = staging_dir.join(format!("{}.part", local_name));
        let final_path = staging_dir.join(local_name);

        let resp = match client.get(&file_url).send().await {
            Ok(r) => match r.error_for_status() {
                Ok(ok) => ok,
                Err(e) => {
                    let _ = fs::remove_dir_all(&staging_dir);
                    emit("failed", format!("下载 {} 失败: {}", local_name, e), completed_bytes, grand_total, 0);
                    return Err(e.into());
                }
            },
            Err(e) => {
                let _ = fs::remove_dir_all(&staging_dir);
                emit("failed", format!("下载 {} 失败: {}", local_name, e), completed_bytes, grand_total, 0);
                return Err(e.into());
            }
        };

        let mut f = File::create(&part_path)?;
        let mut stream = resp.bytes_stream();
        let mut file_bytes = 0u64;
        let mut last_emit = Instant::now();

        while let Some(chunk) = stream.next().await {
            let bytes = chunk.map_err(|e| {
                let _ = fs::remove_dir_all(&staging_dir);
                AppError::from(e)
            })?;
            f.write_all(&bytes)?;
            file_bytes = file_bytes.saturating_add(bytes.len() as u64);

            if last_emit.elapsed() >= Duration::from_millis(120) {
                let cur_total = completed_bytes + file_bytes;
                let elapsed = start_all.elapsed().as_secs_f64().max(0.001);
                let speed = (cur_total as f64 / elapsed) as u64;
                emit(
                    "downloading",
                    format!("正在下载 {}…", local_name),
                    cur_total,
                    grand_total.max(cur_total + approx_size.saturating_sub(file_bytes)),
                    speed,
                );
                last_emit = Instant::now();
            }
        }
        f.flush()?;
        if file_bytes == 0 {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(AppError::Other(format!("下载的模型文件为空: {}", local_name)));
        }
        fs::rename(&part_path, &final_path)?;
        completed_bytes = completed_bytes.saturating_add(file_bytes);
    }

    let backup_dir = paths.mt_models_dir.join(format!(".old-{}", info.id));
    if backup_dir.exists() {
        let _ = fs::remove_dir_all(&backup_dir);
    }
    if target_dir.exists() {
        fs::rename(&target_dir, &backup_dir)?;
    }
    if let Err(e) = fs::rename(&staging_dir, &target_dir) {
        if backup_dir.exists() {
            let _ = fs::rename(&backup_dir, &target_dir);
        }
        emit("failed", format!("安装切换失败: {}", e), completed_bytes, completed_bytes, 0);
        return Err(e.into());
    }
    let _ = fs::remove_dir_all(&backup_dir);

    let record = InstalledRuntime {
        id: info.id.clone(),
        kind: info.kind.clone(),
        name: info.name.clone(),
        version: info.version.clone(),
        install_path: target_dir.to_string_lossy().to_string(),
        source_url: Some(info.download_url.clone()),
        sha256: None,
        size_bytes: completed_bytes as i64,
        is_default: true,
        installed_at: now_unix(),
    };
    db.upsert_runtime(&record)?;
    emit("completed", format!("{} 安装完成", info.name), completed_bytes, completed_bytes, 0);
    Ok(record)
}

fn builtin_ocr_model_entries(installed: &HashMap<String, InstalledRuntime>) -> Vec<RemoteRuntimeInfo> {
    let id = "ocr-rapidocr-japan-v4";
    let inst = installed.get(id);
    vec![RemoteRuntimeInfo {
        id: id.into(),
        kind: "ocr_model".into(),
        name: "RapidOCR 日语 PP-OCRv4 (det + rec + dict)".into(),
        version: "v3.10.0".into(),
        description: "阶段 3B 本地免费离线日文 OCR 模型包（约 15 MB，纯 CPU 毫秒级识别，0 显存占用，需先安装 ONNX Runtime）。".into(),
        asset_name: "rapidocr-japan-pp-ocrv4 (3 files)".into(),
        download_url: "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0".into(),
        checksum_url: None,
        checksum_kind: None,
        expected_digest: None,
        size_bytes: 15_500_000,
        published_at: None,
        installed: inst.is_some(),
        is_default: inst.is_some_and(|i| i.is_default),
        upstream_verified: false,
        manual_only: false,
        manual_guide_url: None,
    }]
}

async fn install_rapidocr_package<F>(
    client: &Client,
    paths: &AppPaths,
    db: &Database,
    info: &RemoteRuntimeInfo,
    emit: &F,
) -> AppResult<InstalledRuntime>
where
    F: Fn(&str, String, u64, u64, u64),
{
    let base_url = info.download_url.trim_end_matches('/');
    let files: &[(&str, &str, u64)] = &[
        ("onnx/PP-OCRv4/det/ch_PP-OCRv4_det_mobile.onnx", "det.onnx", 4_745_517),
        ("onnx/PP-OCRv4/rec/japan_PP-OCRv4_rec_mobile.onnx", "rec.onnx", 10_500_000),
        ("paddle/PP-OCRv4/rec/japan_PP-OCRv4_rec_mobile/japan_dict.txt", "dict.txt", 35_000),
    ];
    let grand_total: u64 = files.iter().map(|(_, _, sz)| *sz).sum();
    let target_dir = paths.ocr_models_dir.join(&info.id);
    let staging_dir = paths.ocr_models_dir.join(format!(".staging-{}", info.id));
    if staging_dir.exists() {
        let _ = fs::remove_dir_all(&staging_dir);
    }
    fs::create_dir_all(&staging_dir)?;

    let mut completed_bytes = 0u64;
    let start_all = Instant::now();
    for (remote_rel, local_name, approx_size) in files {
        let url = format!("{}/{}", base_url, remote_rel);
        let part_path = staging_dir.join(format!("{}.part", local_name));
        let final_path = staging_dir.join(local_name);
        let resp = match client.get(&url).send().await.and_then(|r| r.error_for_status()) {
            Ok(ok) => ok,
            Err(e) => {
                let _ = fs::remove_dir_all(&staging_dir);
                emit("failed", format!("下载 {} 失败: {}", local_name, e), completed_bytes, grand_total, 0);
                return Err(e.into());
            }
        };
        let mut f = File::create(&part_path)?;
        let mut stream = resp.bytes_stream();
        let mut file_bytes = 0u64;
        let mut last_emit = Instant::now();
        while let Some(chunk) = stream.next().await {
            let bytes = chunk.map_err(|e| {
                let _ = fs::remove_dir_all(&staging_dir);
                AppError::from(e)
            })?;
            f.write_all(&bytes)?;
            file_bytes = file_bytes.saturating_add(bytes.len() as u64);
            if last_emit.elapsed() >= Duration::from_millis(100) {
                let cur = completed_bytes + file_bytes;
                let speed = (cur as f64 / start_all.elapsed().as_secs_f64().max(0.001)) as u64;
                emit("downloading", format!("正在下载 {}…", local_name), cur, grand_total.max(cur + approx_size.saturating_sub(file_bytes)), speed);
                last_emit = Instant::now();
            }
        }
        f.flush()?;
        if file_bytes == 0 {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(AppError::Other(format!("OCR 文件为空: {}", local_name)));
        }
        fs::rename(&part_path, &final_path)?;
        completed_bytes = completed_bytes.saturating_add(file_bytes);
    }

    let backup_dir = paths.ocr_models_dir.join(format!(".old-{}", info.id));
    if backup_dir.exists() {
        let _ = fs::remove_dir_all(&backup_dir);
    }
    if target_dir.exists() {
        fs::rename(&target_dir, &backup_dir)?;
    }
    if let Err(e) = fs::rename(&staging_dir, &target_dir) {
        if backup_dir.exists() {
            let _ = fs::rename(&backup_dir, &target_dir);
        }
        return Err(e.into());
    }
    let _ = fs::remove_dir_all(&backup_dir);

    let record = InstalledRuntime {
        id: info.id.clone(),
        kind: info.kind.clone(),
        name: info.name.clone(),
        version: info.version.clone(),
        install_path: target_dir.to_string_lossy().to_string(),
        source_url: Some(info.download_url.clone()),
        sha256: None,
        size_bytes: completed_bytes as i64,
        is_default: true,
        installed_at: now_unix(),
    };
    db.upsert_runtime(&record)?;
    emit("completed", format!("{} 安装完成", info.name), completed_bytes, completed_bytes, 0);
    Ok(record)
}
