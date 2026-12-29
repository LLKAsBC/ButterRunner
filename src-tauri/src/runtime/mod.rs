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

const USER_AGENT: &str = "ButterRunner/0.1.0 (+https://github.com/ButterRunner)";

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

        // mkxp-z only distributes Linux binaries via GitHub Actions artifacts (requires login).
        results.push(mkxp_z_manual_entry(&installed_map));

        if results.len() == 1 && !errors.is_empty() {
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
        let part_path = paths.downloads_dir.join(format!("{}.part", info.id));
        let final_archive = paths.downloads_dir.join(&info.asset_name);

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

        let target_parent = if info.kind == "font" {
            &paths.fonts_dir
        } else {
            &paths.runtimes_dir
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
        let valid_kinds = ["umu", "proton", "font", "nwjs", "easyrpg", "mkxp_z", "renpy"];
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

        if effective.is_file() && kind != "font" && kind != "proton" {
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
        let parent = if existing.kind == "font" {
            &paths.fonts_dir
        } else {
            &paths.runtimes_dir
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
