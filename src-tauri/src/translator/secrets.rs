use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use serde::Serialize;

use crate::error::{AppError, AppResult};
use crate::paths::AppPaths;

const KEYRING_SERVICE: &str = "ButterRunner";
const KEYRING_USER: &str = "openai_api_key";
const FALLBACK_FILENAME: &str = ".secrets.json";

#[derive(Debug, Clone, Serialize)]
pub struct ApiKeyStatus {
    pub configured: bool,
    pub backend: String, // "keyring" | "file_0600" | "none"
    pub masked_preview: Option<String>,
}

fn mask_key(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    if chars.len() <= 8 {
        return "****".into();
    }
    let prefix: String = chars[..4].iter().collect();
    let suffix: String = chars[chars.len() - 4..].iter().collect();
    format!("{}****{}", prefix, suffix)
}

fn fallback_path(paths: &AppPaths) -> std::path::PathBuf {
    paths.config_dir.join(FALLBACK_FILENAME)
}

fn read_fallback_map(path: &Path) -> HashMap<String, String> {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<HashMap<String, String>>(&s).ok())
        .unwrap_or_default()
}

fn write_fallback_map(path: &Path, map: &HashMap<String, String>) -> AppResult<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(map)?;
    fs::write(path, json)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    Ok(())
}

pub fn save_api_key(paths: &AppPaths, raw_key: &str) -> AppResult<ApiKeyStatus> {
    let key = raw_key.trim();
    if key.is_empty() {
        delete_api_key(paths)?;
        return Ok(ApiKeyStatus {
            configured: false,
            backend: "none".into(),
            masked_preview: None,
        });
    }

    if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER) {
        if entry.set_password(key).is_ok() {
            // Remove stale fallback copy if keyring succeeds.
            let fb = fallback_path(paths);
            if fb.exists() {
                let mut map = read_fallback_map(&fb);
                if map.remove(KEYRING_USER).is_some() {
                    let _ = write_fallback_map(&fb, &map);
                }
            }
            return Ok(ApiKeyStatus {
                configured: true,
                backend: "keyring".into(),
                masked_preview: Some(mask_key(key)),
            });
        }
    }

    let fb = fallback_path(paths);
    let mut map = read_fallback_map(&fb);
    map.insert(KEYRING_USER.to_string(), key.to_string());
    write_fallback_map(&fb, &map)?;

    Ok(ApiKeyStatus {
        configured: true,
        backend: "file_0600".into(),
        masked_preview: Some(mask_key(key)),
    })
}

pub fn load_api_key(paths: &AppPaths) -> Option<(String, &'static str)> {
    if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER) {
        if let Ok(val) = entry.get_password() {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some((trimmed.to_string(), "keyring"));
            }
        }
    }
    let fb = fallback_path(paths);
    if fb.is_file() {
        let map = read_fallback_map(&fb);
        if let Some(val) = map.get(KEYRING_USER) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some((trimmed.to_string(), "file_0600"));
            }
        }
    }
    None
}

pub fn delete_api_key(paths: &AppPaths) -> AppResult<()> {
    if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER) {
        let _ = entry.delete_credential();
    }
    let fb = fallback_path(paths);
    if fb.exists() {
        let mut map = read_fallback_map(&fb);
        map.remove(KEYRING_USER);
        if map.is_empty() {
            let _ = fs::remove_file(&fb);
        } else {
            write_fallback_map(&fb, &map)?;
        }
    }
    Ok(())
}

pub fn get_api_key_status(paths: &AppPaths) -> ApiKeyStatus {
    match load_api_key(paths) {
        Some((val, backend)) => ApiKeyStatus {
            configured: true,
            backend: backend.to_string(),
            masked_preview: Some(mask_key(&val)),
        },
        None => ApiKeyStatus {
            configured: false,
            backend: "none".into(),
            masked_preview: None,
        },
    }
}

/// Remove any occurrence of the API key (or significant substring) from logs/error messages.
pub fn redact_secret(text: &str, secret: Option<&str>) -> String {
    let Some(raw) = secret.map(str::trim).filter(|s| !s.is_empty()) else {
        return text.to_string();
    };
    let mut out = text.replace(raw, "***REDACTED***");
    if raw.len() >= 12 {
        let prefix = &raw[..8];
        if out.contains(prefix) {
            out = out.replace(prefix, "***REDACTED***");
        }
    }
    out
}

#[allow(dead_code)]
pub fn save_fallback_key_only(paths: &AppPaths, key: &str) -> AppResult<()> {
    let fb = fallback_path(paths);
    let mut map = read_fallback_map(&fb);
    map.insert(KEYRING_USER.to_string(), key.to_string());
    write_fallback_map(&fb, &map)
}

#[allow(dead_code)]
pub fn require_api_key_error() -> AppError {
    AppError::InvalidInput("未配置 API Key，请前往“设置 → AI 翻译引擎”填写后重试。".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn redacts_secret_from_error_messages() {
        let secret = "sk-live-SUPERSECRETKEY987654321";
        let raw_err = format!("HTTP 401 unauthorized for bearer {}", secret);
        let safe = redact_secret(&raw_err, Some(secret));
        assert!(!safe.contains(secret));
        assert!(!safe.contains("sk-live-"));
        assert!(safe.contains("***REDACTED***"));
    }

    #[test]
    fn fallback_secret_file_uses_0600_permissions() {
        let tmp = TempDir::new().unwrap();
        let paths = AppPaths::from_base(tmp.path());
        paths.ensure_dirs().unwrap();
        save_fallback_key_only(&paths, "sk-test-1234567890").unwrap();
        let fb = fallback_path(&paths);
        let mode = fs::metadata(&fb).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let loaded = read_fallback_map(&fb);
        assert_eq!(loaded.get(KEYRING_USER).map(String::as_str), Some("sk-test-1234567890"));
    }
}
