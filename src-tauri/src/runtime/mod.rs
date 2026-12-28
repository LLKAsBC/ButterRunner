use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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
    pub kind: String, // "umu" | "proton" | "font"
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

        if results.is_empty() && !errors.is_empty() {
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
        // Resolve from cache or refresh catalog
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
                emit("failed", format!("校验失败: {}", e), downloaded_size, info.size_bytes, 0);
                return Err(e);
            }
        };

        let _ = fs::rename(&part_path, &final_archive);

        emit(
            "extracting",
            format!("正在解压安装 {}…", info.name),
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
            if kind_clone == "umu" {
                mark_umu_run_executable(&staging_clone)?;
            }
            Ok::<(), AppError>(())
        })
        .await
        .map_err(|e| AppError::Other(format!("解压线程异常: {}", e)))?;

        if let Err(e) = extract_result {
            let _ = fs::remove_dir_all(&staging_dir);
            let _ = fs::remove_file(&final_archive);
            emit("failed", format!("解压失败: {}", e), downloaded_size, downloaded_size, 0);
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
            emit("failed", format!("安装切换失败: {}", e), downloaded_size, downloaded_size, 0);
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
            // Ensure existing prefixes re-link newly installed fonts on next launch.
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

    pub fn uninstall_runtime(&self, paths: &AppPaths, db: &Database, id: &str) -> AppResult<()> {
        let existing = db
            .delete_runtime(id)?
            .ok_or_else(|| AppError::NotFound(format!("未找到已安装组件: {}", id)))?;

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
        if let Some(asset) = rel
            .assets
            .iter()
            .find(|a| a.name.ends_with("-zipapp.tar"))
        {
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
        // Strictly pick x86_64 archive (exclude aarch64/arm64).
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
    // Note: /releases/latest may point to Serif releases, so filter tags starting with "Sans".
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
        });
        break;
    }
    Ok(out)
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

async fn verify_download(
    client: &Client,
    info: &RemoteRuntimeInfo,
    file_path: &Path,
) -> AppResult<String> {
    let path_clone = file_path.to_path_buf();
    let (sha256_hex, sha512_hex) = tokio::task::spawn_blocking(move || -> AppResult<(String, String)> {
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

    // 1. Check .sha512sum file if upstream provides one (e.g. GE-Proton).
    if let Some(ref sum_url) = info.checksum_url {
        let sum_text = client
            .get(sum_url)
            .send()
            .await?
            .error_for_status()?
            .text()
            .await?;
        let expected_sha512 = sum_text
            .split_whitespace()
            .next()
            .map(|s| s.to_ascii_lowercase())
            .ok_or_else(|| AppError::ChecksumMismatch("上游校验文件内容为空".into()))?;
        if sha512_hex != expected_sha512 {
            return Err(AppError::ChecksumMismatch(format!(
                "SHA-512 不匹配：期望 {}…，实际 {}…",
                &expected_sha512[..expected_sha512.len().min(12)],
                &sha512_hex[..12]
            )));
        }
    }

    // 2. Check GitHub asset digest if present.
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
    if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        let f = File::open(archive_path)?;
        let gz = GzDecoder::new(f);
        let mut ar = Archive::new(gz);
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

fn mark_umu_run_executable(dir: &Path) -> AppResult<()> {
    for entry in WalkDir::new(dir).max_depth(4).into_iter().flatten() {
        if entry.file_type().is_file() && entry.file_name().to_string_lossy() == "umu-run" {
            let mut perms = fs::metadata(entry.path())?.permissions();
            perms.set_mode(perms.mode() | 0o755);
            fs::set_permissions(entry.path(), perms)?;
        }
    }
    Ok(())
}

fn resolve_effective_install_path(kind: &str, target_dir: &Path) -> PathBuf {
    match kind {
        "umu" => {
            for entry in WalkDir::new(target_dir).max_depth(4).into_iter().flatten() {
                if entry.file_type().is_file() && entry.file_name().to_string_lossy() == "umu-run" {
                    return entry.path().to_path_buf();
                }
            }
            target_dir.to_path_buf()
        }
        "proton" => {
            for entry in WalkDir::new(target_dir).max_depth(3).into_iter().flatten() {
                if entry.file_type().is_file() && entry.file_name().to_string_lossy() == "proton" {
                    if let Some(parent) = entry.path().parent() {
                        return parent.to_path_buf();
                    }
                }
            }
            target_dir.to_path_buf()
        }
        _ => target_dir.to_path_buf(),
    }
}
