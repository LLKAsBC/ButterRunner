use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{AppError, AppResult};
use crate::paths::AppPaths;

const SCHEMA_SQL: &str = include_str!("schema.sql");

#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
}

pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProxyMode {
    Direct,
    System,
    Custom,
}

impl Default for ProxyMode {
    fn default() -> Self {
        ProxyMode::Direct
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default)]
    pub proxy_mode: ProxyMode,
    #[serde(default)]
    pub proxy_url: String,
    #[serde(default)]
    pub default_extract_dir: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            proxy_mode: ProxyMode::Direct,
            proxy_url: String::new(),
            default_extract_dir: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettingsPatch {
    pub proxy_mode: Option<ProxyMode>,
    pub proxy_url: Option<String>,
    pub default_extract_dir: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledRuntime {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub version: String,
    pub install_path: String,
    pub source_url: Option<String>,
    pub sha256: Option<String>,
    pub size_bytes: i64,
    pub is_default: bool,
    pub installed_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrefixRecord {
    pub id: String,
    pub name: String,
    pub path: String,
    pub locale: String,
    pub is_shared: bool,
    pub proton_runtime: Option<String>,
    pub fonts_linked: bool,
    pub winetricks: Vec<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchivePasswordEntry {
    pub id: i64,
    pub password: String,
    pub note: String,
    pub hit_count: i64,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanRootRecord {
    pub id: i64,
    pub path: String,
    pub recursive: bool,
    pub auto_watch: bool,
    pub last_scanned_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MtoolProfile {
    pub id: String,
    pub name: String,
    pub tool_kind: String, // "mtool" | "lunatranslator" | "custom"
    pub exe_path: String,
    pub pe_arch: String,   // "x86" | "x64" | "unknown"
    pub default_args: Vec<String>,
    pub is_default: bool,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateMtoolProfileInput {
    pub name: String,
    pub tool_kind: String,
    pub exe_path: String,
    pub pe_arch: String,
    pub default_args: Vec<String>,
    pub is_default: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GameFilter {
    pub search: Option<String>,
    pub engine_id: Option<String>,
    pub has_localization: Option<bool>,
    pub localization_kind: Option<String>, // "all" | "embedded_mtool" | "trs_data_bin" | "manual_trans" | "none"
    pub runner_mode: Option<String>,
    pub tag: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameSummary {
    pub id: String,
    pub title: String,
    pub root_dir: String,
    pub exe_path: String,
    pub pe_arch: String,
    pub engine_id: String,
    pub engine_label: String,
    pub detected_locale: String,
    pub runner_mode: String,
    pub prefix_id: Option<String>,
    pub cover_path: Option<String>,
    pub has_embedded_mtool: bool,
    pub embedded_mtool_exe: Option<String>,
    pub has_trs_data_bin: bool,
    pub has_manual_trans: bool,
    pub prefer_mtool_launch: bool,
    pub tags: Vec<String>,
    pub play_time_seconds: i64,
    pub last_played_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameRecord {
    pub id: String,
    pub title: String,
    pub sort_title: Option<String>,
    pub root_dir: String,
    pub exe_path: String,
    pub pe_arch: String,
    pub engine_id: String,
    pub engine_label: String,
    pub detected_locale: String,
    pub runner_mode: String,
    pub prefix_id: Option<String>,
    pub runtime_override: Option<String>,
    pub cover_path: Option<String>,
    pub has_embedded_mtool: bool,
    pub embedded_mtool_exe: Option<String>,
    pub has_trs_data_bin: bool,
    pub has_manual_trans: bool,
    pub prefer_mtool_launch: bool,
    pub env_overrides: BTreeMap<String, String>,
    pub launch_args: Vec<String>,
    pub save_dirs: Vec<String>,
    pub tags: Vec<String>,
    pub play_time_seconds: i64,
    pub last_played_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpsertGameInput {
    pub title: String,
    pub root_dir: String,
    pub exe_path: String,
    pub pe_arch: String,
    pub engine_id: String,
    pub engine_label: String,
    pub detected_locale: String,
    pub runner_mode: String,
    pub prefix_id: Option<String>,
    pub has_embedded_mtool: bool,
    pub embedded_mtool_exe: Option<String>,
    pub has_trs_data_bin: bool,
    pub has_manual_trans: bool,
    pub save_dirs: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GameConfigPatch {
    pub title: Option<String>,
    pub exe_path: Option<String>,
    pub pe_arch: Option<String>,
    pub detected_locale: Option<String>,
    pub prefix_id: Option<String>,
    pub runtime_override: Option<Option<String>>,
    pub env_overrides: Option<BTreeMap<String, String>>,
    pub launch_args: Option<Vec<String>>,
    pub tags: Option<Vec<String>>,
    pub prefer_mtool_launch: Option<bool>,
    pub embedded_mtool_exe: Option<Option<String>>,
}

impl Database {
    pub fn open(paths: &AppPaths) -> AppResult<Self> {
        let conn = Connection::open(&paths.db_path)?;
        conn.execute_batch(SCHEMA_SQL)?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.run_migrations()?;
        db.seed_default_prefixes(paths)?;
        Ok(db)
    }

    fn lock(&self) -> AppResult<std::sync::MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| AppError::Other("数据库连接锁已损坏".into()))
    }

    fn run_migrations(&self) -> AppResult<()> {
        let conn = self.lock()?;
        let has_winetricks_col: bool = {
            let mut stmt = conn.prepare("PRAGMA table_info(prefixes)")?;
            let names: Vec<String> = stmt
                .query_map([], |row| row.get::<_, String>(1))?
                .filter_map(|r| r.ok())
                .collect();
            names.iter().any(|n| n == "winetricks_json")
        };
        if !has_winetricks_col {
            conn.execute(
                "ALTER TABLE prefixes ADD COLUMN winetricks_json TEXT NOT NULL DEFAULT '[]'",
                [],
            )?;
        }
        let has_history_notes_col: bool = {
            let mut stmt = conn.prepare("PRAGMA table_info(translation_history)")?;
            let names: Vec<String> = stmt
                .query_map([], |row| row.get::<_, String>(1))?
                .filter_map(|r| r.ok())
                .collect();
            names.iter().any(|n| n == "notes")
        };
        if !has_history_notes_col {
            conn.execute(
                "ALTER TABLE translation_history ADD COLUMN notes TEXT NOT NULL DEFAULT ''",
                [],
            )?;
        }
        conn.execute(
            "CREATE TABLE IF NOT EXISTS archive_passwords (
                id           INTEGER PRIMARY KEY AUTOINCREMENT,
                password     TEXT NOT NULL UNIQUE,
                note         TEXT NOT NULL DEFAULT '',
                hit_count    INTEGER NOT NULL DEFAULT 0,
                created_at   INTEGER NOT NULL,
                last_used_at INTEGER
            )",
            [],
        )?;
        Ok(())
    }

    fn seed_default_prefixes(&self, paths: &AppPaths) -> AppResult<()> {
        let conn = self.lock()?;
        let now = now_unix();
        let ja_path = paths.shared_prefix_ja().to_string_lossy().to_string();
        let zh_path = paths.shared_prefix_zh().to_string_lossy().to_string();

        conn.execute(
            "INSERT OR IGNORE INTO prefixes (id, name, path, locale, is_shared, fonts_linked, created_at)
             VALUES (?1, ?2, ?3, ?4, 1, 0, ?5)",
            params!["shared-ja", "默认共享沙盒（日区）", ja_path, "ja_JP.UTF-8", now],
        )?;
        conn.execute(
            "INSERT OR IGNORE INTO prefixes (id, name, path, locale, is_shared, fonts_linked, created_at)
             VALUES (?1, ?2, ?3, ?4, 1, 0, ?5)",
            params!["shared-zh", "默认共享沙盒（中区）", zh_path, "zh_CN.UTF-8", now],
        )?;
        Ok(())
    }

    // --- Scan Roots ---

    pub fn upsert_scan_root(&self, path: &str, recursive: bool) -> AppResult<()> {
        let conn = self.lock()?;
        let now = now_unix();
        conn.execute(
            "INSERT INTO scan_roots (path, recursive, auto_watch, last_scanned_at)
             VALUES (?1, ?2, 0, ?3)
             ON CONFLICT(path) DO UPDATE SET recursive = excluded.recursive, last_scanned_at = excluded.last_scanned_at",
            params![path, if recursive { 1 } else { 0 }, now],
        )?;
        Ok(())
    }

    #[allow(dead_code)]
    pub fn list_scan_roots(&self) -> AppResult<Vec<ScanRootRecord>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, path, recursive, auto_watch, last_scanned_at FROM scan_roots ORDER BY last_scanned_at DESC, id DESC",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok(ScanRootRecord {
                    id: row.get(0)?,
                    path: row.get(1)?,
                    recursive: row.get::<_, i64>(2)? != 0,
                    auto_watch: row.get::<_, i64>(3)? != 0,
                    last_scanned_at: row.get(4)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    // --- Runtimes ---

    pub fn list_runtimes(&self) -> AppResult<Vec<InstalledRuntime>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, kind, name, version, install_path, source_url, sha256, size_bytes, is_default, installed_at
             FROM runtimes ORDER BY kind ASC, is_default DESC, installed_at DESC",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok(InstalledRuntime {
                    id: row.get(0)?,
                    kind: row.get(1)?,
                    name: row.get(2)?,
                    version: row.get(3)?,
                    install_path: row.get(4)?,
                    source_url: row.get(5)?,
                    sha256: row.get(6)?,
                    size_bytes: row.get(7)?,
                    is_default: row.get::<_, i64>(8)? != 0,
                    installed_at: row.get(9)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_runtime_by_id(&self, id: &str) -> AppResult<Option<InstalledRuntime>> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT id, kind, name, version, install_path, source_url, sha256, size_bytes, is_default, installed_at
             FROM runtimes WHERE id = ?1",
            params![id],
            |row| {
                Ok(InstalledRuntime {
                    id: row.get(0)?,
                    kind: row.get(1)?,
                    name: row.get(2)?,
                    version: row.get(3)?,
                    install_path: row.get(4)?,
                    source_url: row.get(5)?,
                    sha256: row.get(6)?,
                    size_bytes: row.get(7)?,
                    is_default: row.get::<_, i64>(8)? != 0,
                    installed_at: row.get(9)?,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn get_default_runtime_by_kind(&self, kind: &str) -> AppResult<Option<InstalledRuntime>> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT id, kind, name, version, install_path, source_url, sha256, size_bytes, is_default, installed_at
             FROM runtimes WHERE kind = ?1 ORDER BY is_default DESC, installed_at DESC LIMIT 1",
            params![kind],
            |row| {
                Ok(InstalledRuntime {
                    id: row.get(0)?,
                    kind: row.get(1)?,
                    name: row.get(2)?,
                    version: row.get(3)?,
                    install_path: row.get(4)?,
                    source_url: row.get(5)?,
                    sha256: row.get(6)?,
                    size_bytes: row.get(7)?,
                    is_default: row.get::<_, i64>(8)? != 0,
                    installed_at: row.get(9)?,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn upsert_runtime(&self, rt: &InstalledRuntime) -> AppResult<()> {
        let conn = self.lock()?;
        let has_default: i64 = conn.query_row(
            "SELECT COUNT(*) FROM runtimes WHERE kind = ?1 AND is_default = 1 AND id != ?2",
            params![rt.kind, rt.id],
            |r| r.get(0),
        )?;
        let is_default = if rt.is_default || has_default == 0 {
            1
        } else {
            0
        };
        if is_default == 1 {
            conn.execute(
                "UPDATE runtimes SET is_default = 0 WHERE kind = ?1 AND id != ?2",
                params![rt.kind, rt.id],
            )?;
        }
        conn.execute(
            "INSERT INTO runtimes (id, kind, name, version, install_path, source_url, sha256, size_bytes, is_default, installed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               version = excluded.version,
               install_path = excluded.install_path,
               source_url = excluded.source_url,
               sha256 = excluded.sha256,
               size_bytes = excluded.size_bytes,
               is_default = excluded.is_default,
               installed_at = excluded.installed_at",
            params![
                rt.id,
                rt.kind,
                rt.name,
                rt.version,
                rt.install_path,
                rt.source_url,
                rt.sha256,
                rt.size_bytes,
                is_default,
                rt.installed_at,
            ],
        )?;
        Ok(())
    }

    pub fn set_default_runtime(&self, id: &str) -> AppResult<()> {
        let conn = self.lock()?;
        let kind: Option<String> = conn
            .query_row("SELECT kind FROM runtimes WHERE id = ?1", params![id], |r| {
                r.get(0)
            })
            .optional()?;
        let kind = kind.ok_or_else(|| AppError::NotFound(format!("运行时不存在: {}", id)))?;
        conn.execute(
            "UPDATE runtimes SET is_default = 0 WHERE kind = ?1",
            params![kind],
        )?;
        conn.execute(
            "UPDATE runtimes SET is_default = 1 WHERE id = ?1",
            params![id],
        )?;
        Ok(())
    }

    pub fn delete_runtime(&self, id: &str) -> AppResult<Option<InstalledRuntime>> {
        let existing = self.get_runtime_by_id(id)?;
        if let Some(ref rt) = existing {
            let conn = self.lock()?;
            conn.execute("DELETE FROM runtimes WHERE id = ?1", params![id])?;
            if rt.is_default {
                let next_id: Option<String> = conn
                    .query_row(
                        "SELECT id FROM runtimes WHERE kind = ?1 ORDER BY installed_at DESC LIMIT 1",
                        params![rt.kind],
                        |r| r.get(0),
                    )
                    .optional()?;
                if let Some(nid) = next_id {
                    conn.execute(
                        "UPDATE runtimes SET is_default = 1 WHERE id = ?1",
                        params![nid],
                    )?;
                }
            }
        }
        Ok(existing)
    }

    // --- Prefixes ---

    pub fn list_prefixes(&self) -> AppResult<Vec<PrefixRecord>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, name, path, locale, is_shared, proton_runtime, fonts_linked, winetricks_json, created_at
             FROM prefixes ORDER BY is_shared DESC, created_at ASC",
        )?;
        let rows = stmt
            .query_map([], |row| {
                let wt_str: String = row.get(7)?;
                Ok(PrefixRecord {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    path: row.get(2)?,
                    locale: row.get(3)?,
                    is_shared: row.get::<_, i64>(4)? != 0,
                    proton_runtime: row.get(5)?,
                    fonts_linked: row.get::<_, i64>(6)? != 0,
                    winetricks: serde_json::from_str(&wt_str).unwrap_or_default(),
                    created_at: row.get(8)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_prefix(&self, id: &str) -> AppResult<Option<PrefixRecord>> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT id, name, path, locale, is_shared, proton_runtime, fonts_linked, winetricks_json, created_at
             FROM prefixes WHERE id = ?1",
            params![id],
            |row| {
                let wt_str: String = row.get(7)?;
                Ok(PrefixRecord {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    path: row.get(2)?,
                    locale: row.get(3)?,
                    is_shared: row.get::<_, i64>(4)? != 0,
                    proton_runtime: row.get(5)?,
                    fonts_linked: row.get::<_, i64>(6)? != 0,
                    winetricks: serde_json::from_str(&wt_str).unwrap_or_default(),
                    created_at: row.get(8)?,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn create_dedicated_prefix(
        &self,
        game_id: &str,
        game_title: &str,
        locale: &str,
        path: &str,
    ) -> AppResult<PrefixRecord> {
        let prefix_id = format!("game-{}", game_id);
        let name = format!("独立沙盒（{}）", game_title);
        let now = now_unix();
        {
            let conn = self.lock()?;
            conn.execute(
                "INSERT OR IGNORE INTO prefixes (id, name, path, locale, is_shared, fonts_linked, winetricks_json, created_at)
                 VALUES (?1, ?2, ?3, ?4, 0, 0, '[]', ?5)",
                params![prefix_id, name, path, locale, now],
            )?;
        }
        self.get_prefix(&prefix_id)?
            .ok_or_else(|| AppError::Other("创建独立沙盒后无法读取记录".into()))
    }

    pub fn record_prefix_winetricks(&self, prefix_id: &str, verbs: &[String]) -> AppResult<()> {
        let Some(mut pfx) = self.get_prefix(prefix_id)? else {
            return Ok(());
        };
        for v in verbs {
            let trimmed = v.trim();
            if !trimmed.is_empty() && !pfx.winetricks.iter().any(|x| x == trimmed) {
                pfx.winetricks.push(trimmed.to_string());
            }
        }
        let json = serde_json::to_string(&pfx.winetricks)?;
        let conn = self.lock()?;
        conn.execute(
            "UPDATE prefixes SET winetricks_json = ?2 WHERE id = ?1",
            params![prefix_id, json],
        )?;
        Ok(())
    }

    pub fn mark_prefix_fonts_linked(&self, id: &str, linked: bool) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "UPDATE prefixes SET fonts_linked = ?1 WHERE id = ?2",
            params![if linked { 1 } else { 0 }, id],
        )?;
        Ok(())
    }

    pub fn reset_all_prefix_fonts_linked(&self) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute("UPDATE prefixes SET fonts_linked = 0", [])?;
        Ok(())
    }

    // --- MTool External Profiles ---

    pub fn list_mtool_profiles(&self) -> AppResult<Vec<MtoolProfile>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, name, tool_kind, exe_path, pe_arch, default_args, is_default, created_at
             FROM mtool_profiles ORDER BY is_default DESC, created_at DESC",
        )?;
        let rows = stmt
            .query_map([], |row| {
                let args_str: String = row.get(5)?;
                Ok(MtoolProfile {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    tool_kind: row.get(2)?,
                    exe_path: row.get(3)?,
                    pe_arch: row.get(4)?,
                    default_args: serde_json::from_str(&args_str).unwrap_or_default(),
                    is_default: row.get::<_, i64>(6)? != 0,
                    created_at: row.get(7)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_mtool_profile(&self, id: &str) -> AppResult<Option<MtoolProfile>> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT id, name, tool_kind, exe_path, pe_arch, default_args, is_default, created_at
             FROM mtool_profiles WHERE id = ?1",
            params![id],
            |row| {
                let args_str: String = row.get(5)?;
                Ok(MtoolProfile {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    tool_kind: row.get(2)?,
                    exe_path: row.get(3)?,
                    pe_arch: row.get(4)?,
                    default_args: serde_json::from_str(&args_str).unwrap_or_default(),
                    is_default: row.get::<_, i64>(6)? != 0,
                    created_at: row.get(7)?,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn create_mtool_profile(&self, input: &CreateMtoolProfileInput) -> AppResult<MtoolProfile> {
        let id = Uuid::new_v4().to_string();
        let now = now_unix();
        let args_json = serde_json::to_string(&input.default_args)?;
        {
            let conn = self.lock()?;
            let count: i64 = conn.query_row("SELECT COUNT(*) FROM mtool_profiles", [], |r| r.get(0))?;
            let is_default = if input.is_default || count == 0 { 1 } else { 0 };
            if is_default == 1 {
                conn.execute("UPDATE mtool_profiles SET is_default = 0", [])?;
            }
            conn.execute(
                "INSERT INTO mtool_profiles (id, name, tool_kind, exe_path, pe_arch, default_args, is_default, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    id,
                    input.name.trim(),
                    input.tool_kind,
                    input.exe_path.trim(),
                    input.pe_arch,
                    args_json,
                    is_default,
                    now,
                ],
            )?;
        }
        self.get_mtool_profile(&id)?
            .ok_or_else(|| AppError::Other("创建外置汉化工具配置后无法读取".into()))
    }

    pub fn set_default_mtool_profile(&self, id: &str) -> AppResult<()> {
        let conn = self.lock()?;
        let exists: Option<String> = conn
            .query_row("SELECT id FROM mtool_profiles WHERE id = ?1", params![id], |r| r.get(0))
            .optional()?;
        if exists.is_none() {
            return Err(AppError::NotFound(format!("外置工具配置不存在: {}", id)));
        }
        conn.execute("UPDATE mtool_profiles SET is_default = 0", [])?;
        conn.execute("UPDATE mtool_profiles SET is_default = 1 WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn delete_mtool_profile(&self, id: &str) -> AppResult<()> {
        let existing = self.get_mtool_profile(id)?;
        let conn = self.lock()?;
        conn.execute("DELETE FROM mtool_profiles WHERE id = ?1", params![id])?;
        if existing.is_some_and(|p| p.is_default) {
            let next: Option<String> = conn
                .query_row(
                    "SELECT id FROM mtool_profiles ORDER BY created_at DESC LIMIT 1",
                    [],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(nid) = next {
                conn.execute("UPDATE mtool_profiles SET is_default = 1 WHERE id = ?1", params![nid])?;
            }
        }
        Ok(())
    }

    // --- Games ---

    pub fn upsert_game(&self, input: &UpsertGameInput) -> AppResult<(GameRecord, bool)> {
        let now = now_unix();
        let existing_id: Option<String> = {
            let conn = self.lock()?;
            conn.query_row(
                "SELECT id FROM games WHERE root_dir = ?1",
                params![input.root_dir],
                |r| r.get(0),
            )
            .optional()?
        };

        let is_new = existing_id.is_none();
        let id = existing_id.unwrap_or_else(|| Uuid::new_v4().to_string());
        let save_dirs_json = serde_json::to_string(&input.save_dirs)?;
        // Default prefer_mtool_launch = 1 when embedded MTool is detected on a newly added game.
        let default_prefer_mtool = if input.has_embedded_mtool { 1 } else { 0 };

        {
            let conn = self.lock()?;
            if is_new {
                conn.execute(
                    "INSERT INTO games (
                        id, title, sort_title, root_dir, exe_path, pe_arch,
                        engine_id, engine_label, detected_locale, runner_mode, prefix_id,
                        has_embedded_mtool, embedded_mtool_exe, has_trs_data_bin, has_manual_trans,
                        prefer_mtool_launch, save_dirs_json, created_at, updated_at
                    ) VALUES (
                        ?1, ?2, ?3, ?4, ?5, ?6,
                        ?7, ?8, ?9, ?10, ?11,
                        ?12, ?13, ?14, ?15,
                        ?16, ?17, ?18, ?18
                    )",
                    params![
                        id,
                        input.title,
                        input.title.to_lowercase(),
                        input.root_dir,
                        input.exe_path,
                        input.pe_arch,
                        input.engine_id,
                        input.engine_label,
                        input.detected_locale,
                        input.runner_mode,
                        input.prefix_id,
                        if input.has_embedded_mtool { 1 } else { 0 },
                        input.embedded_mtool_exe,
                        if input.has_trs_data_bin { 1 } else { 0 },
                        if input.has_manual_trans { 1 } else { 0 },
                        default_prefer_mtool,
                        save_dirs_json,
                        now,
                    ],
                )?;
            } else {
                // Keep user's custom title/exe/locale/runner_mode/env overrides when re-scanning.
                conn.execute(
                    "UPDATE games SET
                        engine_id = ?2,
                        engine_label = ?3,
                        has_embedded_mtool = ?4,
                        embedded_mtool_exe = ?5,
                        has_trs_data_bin = ?6,
                        has_manual_trans = ?7,
                        save_dirs_json = ?8,
                        updated_at = ?9
                     WHERE id = ?1",
                    params![
                        id,
                        input.engine_id,
                        input.engine_label,
                        if input.has_embedded_mtool { 1 } else { 0 },
                        input.embedded_mtool_exe,
                        if input.has_trs_data_bin { 1 } else { 0 },
                        if input.has_manual_trans { 1 } else { 0 },
                        save_dirs_json,
                        now,
                    ],
                )?;
            }
        }

        let record = self
            .get_game_by_id(&id)?
            .ok_or_else(|| AppError::Other("写入游戏记录后无法读取".into()))?;
        Ok((record, is_new))
    }

    pub fn set_game_runner_mode(&self, id: &str, runner_mode: &str) -> AppResult<()> {
        let now = now_unix();
        let conn = self.lock()?;
        conn.execute(
            "UPDATE games SET runner_mode = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, runner_mode, now],
        )?;
        Ok(())
    }

    pub fn set_game_cover(&self, id: &str, cover_path: Option<&str>) -> AppResult<()> {
        let now = now_unix();
        let conn = self.lock()?;
        conn.execute(
            "UPDATE games SET cover_path = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, cover_path, now],
        )?;
        Ok(())
    }

    pub fn list_games(&self, filter: Option<&GameFilter>) -> AppResult<Vec<GameSummary>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, title, root_dir, exe_path, pe_arch, engine_id, engine_label,
                    detected_locale, runner_mode, prefix_id, cover_path,
                    has_embedded_mtool, embedded_mtool_exe, has_trs_data_bin, has_manual_trans,
                    prefer_mtool_launch, tags_json,
                    play_time_seconds, last_played_at, created_at, updated_at
             FROM games
             ORDER BY COALESCE(last_played_at, 0) DESC, updated_at DESC, title ASC",
        )?;

        let all = stmt
            .query_map([], |row| {
                let tags_str: String = row.get(16)?;
                Ok(GameSummary {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    root_dir: row.get(2)?,
                    exe_path: row.get(3)?,
                    pe_arch: row.get(4)?,
                    engine_id: row.get(5)?,
                    engine_label: row.get(6)?,
                    detected_locale: row.get(7)?,
                    runner_mode: row.get(8)?,
                    prefix_id: row.get(9)?,
                    cover_path: row.get(10)?,
                    has_embedded_mtool: row.get::<_, i64>(11)? != 0,
                    embedded_mtool_exe: row.get(12)?,
                    has_trs_data_bin: row.get::<_, i64>(13)? != 0,
                    has_manual_trans: row.get::<_, i64>(14)? != 0,
                    prefer_mtool_launch: row.get::<_, i64>(15)? != 0,
                    tags: serde_json::from_str(&tags_str).unwrap_or_default(),
                    play_time_seconds: row.get(17)?,
                    last_played_at: row.get(18)?,
                    created_at: row.get(19)?,
                    updated_at: row.get(20)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let Some(f) = filter else {
            return Ok(all);
        };

        let search = f
            .search
            .as_ref()
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty());

        Ok(all
            .into_iter()
            .filter(|g| {
                if let Some(ref kw) = search {
                    let hay = format!(
                        "{} {} {} {}",
                        g.title,
                        g.engine_label,
                        g.root_dir,
                        g.tags.join(" ")
                    )
                    .to_lowercase();
                    if !hay.contains(kw) {
                        return false;
                    }
                }
                if let Some(ref eid) = f.engine_id {
                    if !eid.is_empty() && eid != "all" && g.engine_id != *eid {
                        return false;
                    }
                }
                if let Some(ref mode) = f.runner_mode {
                    if !mode.is_empty() && mode != "all" {
                        if mode == "native" {
                            if g.runner_mode == "proton" {
                                return false;
                            }
                        } else if g.runner_mode != *mode {
                            return false;
                        }
                    }
                }
                if let Some(ref loc_kind) = f.localization_kind {
                    match loc_kind.as_str() {
                        "embedded_mtool" if !g.has_embedded_mtool => return false,
                        "trs_data_bin" if !g.has_trs_data_bin => return false,
                        "manual_trans" if !g.has_manual_trans => return false,
                        "none"
                            if g.has_embedded_mtool
                                || g.has_trs_data_bin
                                || g.has_manual_trans =>
                        {
                            return false;
                        }
                        _ => {}
                    }
                }
                if let Some(want_loc) = f.has_localization {
                    let has_loc =
                        g.has_embedded_mtool || g.has_trs_data_bin || g.has_manual_trans;
                    if has_loc != want_loc {
                        return false;
                    }
                }
                if let Some(ref tag) = f.tag {
                    if !tag.is_empty() && tag != "all" && !g.tags.iter().any(|t| t == tag) {
                        return false;
                    }
                }
                true
            })
            .collect())
    }

    pub fn get_game_by_id(&self, id: &str) -> AppResult<Option<GameRecord>> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT id, title, sort_title, root_dir, exe_path, pe_arch, engine_id, engine_label,
                    detected_locale, runner_mode, prefix_id, runtime_override, cover_path,
                    has_embedded_mtool, embedded_mtool_exe, has_trs_data_bin, has_manual_trans,
                    prefer_mtool_launch, env_overrides_json, launch_args_json, save_dirs_json, tags_json,
                    play_time_seconds, last_played_at, created_at, updated_at
             FROM games WHERE id = ?1",
            params![id],
            |row| {
                let env_str: String = row.get(18)?;
                let args_str: String = row.get(19)?;
                let saves_str: String = row.get(20)?;
                let tags_str: String = row.get(21)?;
                Ok(GameRecord {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    sort_title: row.get(2)?,
                    root_dir: row.get(3)?,
                    exe_path: row.get(4)?,
                    pe_arch: row.get(5)?,
                    engine_id: row.get(6)?,
                    engine_label: row.get(7)?,
                    detected_locale: row.get(8)?,
                    runner_mode: row.get(9)?,
                    prefix_id: row.get(10)?,
                    runtime_override: row.get(11)?,
                    cover_path: row.get(12)?,
                    has_embedded_mtool: row.get::<_, i64>(13)? != 0,
                    embedded_mtool_exe: row.get(14)?,
                    has_trs_data_bin: row.get::<_, i64>(15)? != 0,
                    has_manual_trans: row.get::<_, i64>(16)? != 0,
                    prefer_mtool_launch: row.get::<_, i64>(17)? != 0,
                    env_overrides: serde_json::from_str(&env_str).unwrap_or_default(),
                    launch_args: serde_json::from_str(&args_str).unwrap_or_default(),
                    save_dirs: serde_json::from_str(&saves_str).unwrap_or_default(),
                    tags: serde_json::from_str(&tags_str).unwrap_or_default(),
                    play_time_seconds: row.get(22)?,
                    last_played_at: row.get(23)?,
                    created_at: row.get(24)?,
                    updated_at: row.get(25)?,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn update_game_config(&self, id: &str, patch: &GameConfigPatch) -> AppResult<GameRecord> {
        let mut current = self
            .get_game_by_id(id)?
            .ok_or_else(|| AppError::NotFound(format!("游戏不存在: {}", id)))?;

        if let Some(ref title) = patch.title {
            let trimmed = title.trim();
            if !trimmed.is_empty() {
                current.title = trimmed.to_string();
                current.sort_title = Some(trimmed.to_lowercase());
            }
        }
        if let Some(ref exe) = patch.exe_path {
            current.exe_path = exe.clone();
        }
        if let Some(ref arch) = patch.pe_arch {
            current.pe_arch = arch.clone();
        }
        if let Some(ref loc) = patch.detected_locale {
            current.detected_locale = loc.clone();
        }
        if let Some(ref pfx) = patch.prefix_id {
            current.prefix_id = Some(pfx.clone());
        }
        if let Some(ref rt) = patch.runtime_override {
            current.runtime_override = rt.clone();
        }
        if let Some(ref env) = patch.env_overrides {
            current.env_overrides = env.clone();
        }
        if let Some(ref args) = patch.launch_args {
            current.launch_args = args.clone();
        }
        if let Some(ref tags) = patch.tags {
            current.tags = tags
                .iter()
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty())
                .collect();
        }
        if let Some(prefer) = patch.prefer_mtool_launch {
            current.prefer_mtool_launch = prefer;
        }
        if let Some(ref mtool_opt) = patch.embedded_mtool_exe {
            match mtool_opt.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(path) => {
                    current.embedded_mtool_exe = Some(path.to_string());
                    current.has_embedded_mtool = true;
                }
                None => {
                    current.embedded_mtool_exe = None;
                    current.has_embedded_mtool = false;
                    current.prefer_mtool_launch = false;
                }
            }
        }

        let now = now_unix();
        let env_json = serde_json::to_string(&current.env_overrides)?;
        let args_json = serde_json::to_string(&current.launch_args)?;
        let tags_json = serde_json::to_string(&current.tags)?;

        {
            let conn = self.lock()?;
            conn.execute(
                "UPDATE games SET
                    title = ?2,
                    sort_title = ?3,
                    exe_path = ?4,
                    pe_arch = ?5,
                    detected_locale = ?6,
                    prefix_id = ?7,
                    runtime_override = ?8,
                    env_overrides_json = ?9,
                    launch_args_json = ?10,
                    tags_json = ?11,
                    prefer_mtool_launch = ?12,
                    has_embedded_mtool = ?13,
                    embedded_mtool_exe = ?14,
                    updated_at = ?15
                 WHERE id = ?1",
                params![
                    id,
                    current.title,
                    current.sort_title,
                    current.exe_path,
                    current.pe_arch,
                    current.detected_locale,
                    current.prefix_id,
                    current.runtime_override,
                    env_json,
                    args_json,
                    tags_json,
                    if current.prefer_mtool_launch { 1 } else { 0 },
                    if current.has_embedded_mtool { 1 } else { 0 },
                    current.embedded_mtool_exe,
                    now,
                ],
            )?;
        }

        self.get_game_by_id(id)?
            .ok_or_else(|| AppError::NotFound(format!("游戏不存在: {}", id)))
    }

    pub fn delete_game(&self, id: &str) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute("DELETE FROM games WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn record_game_launch(&self, id: &str) -> AppResult<()> {
        let conn = self.lock()?;
        let now = now_unix();
        conn.execute(
            "UPDATE games SET last_played_at = ?2, updated_at = ?2 WHERE id = ?1",
            params![id, now],
        )?;
        Ok(())
    }

    pub fn add_play_time(&self, id: &str, seconds: i64) -> AppResult<()> {
        if seconds <= 0 {
            return Ok(());
        }
        let conn = self.lock()?;
        let now = now_unix();
        conn.execute(
            "UPDATE games SET play_time_seconds = play_time_seconds + ?2, updated_at = ?3 WHERE id = ?1",
            params![id, seconds, now],
        )?;
        Ok(())
    }

    // --- Archive Password Book ---

    pub fn list_archive_passwords(&self) -> AppResult<Vec<ArchivePasswordEntry>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, password, note, hit_count, created_at, last_used_at
             FROM archive_passwords
             ORDER BY hit_count DESC, COALESCE(last_used_at, 0) DESC, id DESC",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok(ArchivePasswordEntry {
                    id: row.get(0)?,
                    password: row.get(1)?,
                    note: row.get(2)?,
                    hit_count: row.get(3)?,
                    created_at: row.get(4)?,
                    last_used_at: row.get(5)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn add_archive_password(&self, password: &str, note: &str) -> AppResult<ArchivePasswordEntry> {
        let pwd = password.trim();
        if pwd.is_empty() {
            return Err(AppError::InvalidInput("密码不能为空".into()));
        }
        let clean_note = note.trim();
        let now = now_unix();
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO archive_passwords (password, note, hit_count, created_at)
             VALUES (?1, ?2, 0, ?3)
             ON CONFLICT(password) DO UPDATE SET
               note = CASE WHEN excluded.note != '' THEN excluded.note ELSE archive_passwords.note END",
            params![pwd, clean_note, now],
        )?;
        conn.query_row(
            "SELECT id, password, note, hit_count, created_at, last_used_at
             FROM archive_passwords WHERE password = ?1",
            params![pwd],
            |row| {
                Ok(ArchivePasswordEntry {
                    id: row.get(0)?,
                    password: row.get(1)?,
                    note: row.get(2)?,
                    hit_count: row.get(3)?,
                    created_at: row.get(4)?,
                    last_used_at: row.get(5)?,
                })
            },
        )
        .map_err(Into::into)
    }

    pub fn batch_add_archive_passwords(&self, raw_text: &str) -> AppResult<usize> {
        let now = now_unix();
        let conn = self.lock()?;
        let mut added = 0usize;
        for line in raw_text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let (pwd, note) = match trimmed.split_once('#') {
                Some((p, n)) => (p.trim(), n.trim()),
                None => (trimmed, ""),
            };
            if pwd.is_empty() {
                continue;
            }
            let changed = conn.execute(
                "INSERT INTO archive_passwords (password, note, hit_count, created_at)
                 VALUES (?1, ?2, 0, ?3)
                 ON CONFLICT(password) DO NOTHING",
                params![pwd, note, now],
            )?;
            if changed > 0 {
                added += 1;
            }
        }
        Ok(added)
    }

    pub fn delete_archive_password(&self, id: i64) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute("DELETE FROM archive_passwords WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn record_password_hit(&self, password: &str) -> AppResult<()> {
        let pwd = password.trim();
        if pwd.is_empty() {
            return Ok(());
        }
        let now = now_unix();
        let conn = self.lock()?;
        conn.execute(
            "UPDATE archive_passwords SET hit_count = hit_count + 1, last_used_at = ?2 WHERE password = ?1",
            params![pwd, now],
        )?;
        Ok(())
    }

    // --- App Settings ---

    pub fn get_app_settings(&self) -> AppResult<AppSettings> {
        let conn = self.lock()?;
        let value: Option<String> = conn
            .query_row(
                "SELECT value_json FROM app_settings WHERE key = 'general'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        match value {
            Some(s) => Ok(serde_json::from_str(&s).unwrap_or_default()),
            None => Ok(AppSettings::default()),
        }
    }

    pub fn update_app_settings(&self, patch: &AppSettingsPatch) -> AppResult<AppSettings> {
        let mut settings = self.get_app_settings()?;
        if let Some(ref mode) = patch.proxy_mode {
            settings.proxy_mode = mode.clone();
        }
        if let Some(ref url) = patch.proxy_url {
            settings.proxy_url = url.trim().to_string();
        }
        if let Some(ref dir) = patch.default_extract_dir {
            settings.default_extract_dir = dir.trim().to_string();
        }
        let json = serde_json::to_string(&settings)?;
        let now = now_unix();
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO app_settings (key, value_json, updated_at)
             VALUES ('general', ?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
            params![json, now],
        )?;
        Ok(settings)
    }

    // --- Translator Settings ---

    pub fn get_translator_settings(&self) -> AppResult<TranslatorSettings> {
        let conn = self.lock()?;
        let value: Option<String> = conn
            .query_row(
                "SELECT value_json FROM app_settings WHERE key = 'translator_settings'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        match value {
            Some(s) => Ok(serde_json::from_str(&s).unwrap_or_default()),
            None => Ok(TranslatorSettings::default()),
        }
    }

    pub fn save_translator_settings(
        &self,
        settings: &TranslatorSettings,
    ) -> AppResult<TranslatorSettings> {
        let mut clean = settings.clone();
        clean.context_window_size = clean.context_window_size.clamp(5, 30);
        clean.overlay_opacity = clean.overlay_opacity.clamp(0.15, 1.0);
        clean.overlay_font_size = clean.overlay_font_size.clamp(12, 48);
        clean.openai_temperature = clean.openai_temperature.clamp(0.0, 2.0);
        clean.openai_timeout_ms = clean.openai_timeout_ms.clamp(3_000, 180_000);
        clean.debounce_ms = clean.debounce_ms.clamp(50, 3_000);
        clean.llama_ctx_size = clean.llama_ctx_size.clamp(512, 8192);
        clean.llama_threads = clean.llama_threads.clamp(1, 64);
        if clean.llama_port == 0 {
            clean.llama_port = 18432;
        }
        let json = serde_json::to_string(&clean)?;
        let now = now_unix();
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO app_settings (key, value_json, updated_at)
             VALUES ('translator_settings', ?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
            params![json, now],
        )?;
        Ok(clean)
    }

    // --- Translation Glossary ---

    pub fn list_glossary(&self, game_id: &str) -> AppResult<Vec<GlossaryEntry>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, game_id, source_term, target_term, category, status, notes, hit_count, created_at, updated_at
             FROM translation_glossary
             WHERE game_id = ?1
             ORDER BY CASE WHEN status = 'locked' THEN 0 ELSE 1 END, hit_count DESC, updated_at DESC",
        )?;
        let rows = stmt
            .query_map(params![game_id], |row| {
                Ok(GlossaryEntry {
                    id: row.get(0)?,
                    game_id: row.get(1)?,
                    source_term: row.get(2)?,
                    target_term: row.get(3)?,
                    category: row.get(4)?,
                    status: row.get(5)?,
                    notes: row.get(6)?,
                    hit_count: row.get(7)?,
                    created_at: row.get(8)?,
                    updated_at: row.get(9)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Upsert a glossary entry.
    /// Hard safety rule: an existing `locked` entry can NEVER be overwritten by `status = 'auto'`.
    pub fn upsert_glossary_term(&self, input: &UpsertGlossaryInput) -> AppResult<GlossaryEntry> {
        let src = input.source_term.trim();
        let dst = input.target_term.trim();
        if src.is_empty() || dst.is_empty() {
            return Err(AppError::InvalidInput("词条原文和译名不能为空".into()));
        }
        let category = match input.category.as_str() {
            "person" | "title" | "place" | "skill" | "other" => input.category.as_str(),
            _ => "other",
        };
        let status = if input.status == "locked" { "locked" } else { "auto" };
        let notes = input.notes.trim();
        let now = now_unix();

        {
            let conn = self.lock()?;
            let existing: Option<(i64, String)> = conn
                .query_row(
                    "SELECT id, status FROM translation_glossary WHERE game_id = ?1 AND source_term = ?2",
                    params![input.game_id, src],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;

            match existing {
                Some((id, existing_status)) => {
                    if existing_status == "locked" && status == "auto" {
                        // Never overwrite locked entries with automatic suggestions.
                    } else {
                        conn.execute(
                            "UPDATE translation_glossary
                             SET target_term = ?2, category = ?3, status = ?4, notes = ?5, updated_at = ?6
                             WHERE id = ?1",
                            params![id, dst, category, status, notes, now],
                        )?;
                    }
                }
                None => {
                    conn.execute(
                        "INSERT INTO translation_glossary
                         (game_id, source_term, target_term, category, status, notes, hit_count, created_at, updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?7)",
                        params![input.game_id, src, dst, category, status, notes, now],
                    )?;
                }
            }
        }

        let conn = self.lock()?;
        conn.query_row(
            "SELECT id, game_id, source_term, target_term, category, status, notes, hit_count, created_at, updated_at
             FROM translation_glossary WHERE game_id = ?1 AND source_term = ?2",
            params![input.game_id, src],
            |row| {
                Ok(GlossaryEntry {
                    id: row.get(0)?,
                    game_id: row.get(1)?,
                    source_term: row.get(2)?,
                    target_term: row.get(3)?,
                    category: row.get(4)?,
                    status: row.get(5)?,
                    notes: row.get(6)?,
                    hit_count: row.get(7)?,
                    created_at: row.get(8)?,
                    updated_at: row.get(9)?,
                })
            },
        )
        .map_err(Into::into)
    }

    pub fn set_glossary_lock(&self, id: i64, locked: bool) -> AppResult<()> {
        let status = if locked { "locked" } else { "auto" };
        let now = now_unix();
        let conn = self.lock()?;
        conn.execute(
            "UPDATE translation_glossary SET status = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, status, now],
        )?;
        Ok(())
    }

    pub fn delete_glossary_term(&self, id: i64) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute("DELETE FROM translation_glossary WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn record_glossary_hits(&self, ids: &[i64]) -> AppResult<()> {
        if ids.is_empty() {
            return Ok(());
        }
        let conn = self.lock()?;
        for id in ids {
            conn.execute(
                "UPDATE translation_glossary SET hit_count = hit_count + 1 WHERE id = ?1",
                params![id],
            )?;
        }
        Ok(())
    }

    // --- Translation History & Chapter Epoch ---

    pub fn get_current_chapter_epoch(&self, game_id: &str) -> AppResult<i64> {
        let key = format!("chapter_epoch:{}", game_id);
        let conn = self.lock()?;
        let val: Option<String> = conn
            .query_row(
                "SELECT value_json FROM app_settings WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()?;
        Ok(val
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0))
    }

    pub fn bump_chapter_epoch(&self, game_id: &str) -> AppResult<i64> {
        let next = self.get_current_chapter_epoch(game_id)? + 1;
        let key = format!("chapter_epoch:{}", game_id);
        let now = now_unix();
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO app_settings (key, value_json, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
            params![key, next.to_string(), now],
        )?;
        Ok(next)
    }

    pub fn append_translation_history(
        &self,
        input: &AppendHistoryInput,
    ) -> AppResult<TranslationHistoryEntry> {
        let now = now_unix();
        let id = {
            let conn = self.lock()?;
            conn.execute(
                "INSERT INTO translation_history
                 (game_id, speaker_src, speaker_dst, source_text, translated_text, source_mode, chapter_epoch, notes, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    input.game_id,
                    input.speaker_src,
                    input.speaker_dst,
                    input.source_text,
                    input.translated_text,
                    input.source_mode,
                    input.chapter_epoch,
                    input.notes,
                    now
                ],
            )?;
            conn.last_insert_rowid()
        };
        Ok(TranslationHistoryEntry {
            id,
            game_id: input.game_id.clone(),
            speaker_src: input.speaker_src.clone(),
            speaker_dst: input.speaker_dst.clone(),
            source_text: input.source_text.clone(),
            translated_text: input.translated_text.clone(),
            source_mode: input.source_mode.clone(),
            chapter_epoch: input.chapter_epoch,
            notes: input.notes.clone(),
            created_at: now,
        })
    }

    pub fn list_translation_history(
        &self,
        game_id: &str,
        limit: usize,
    ) -> AppResult<Vec<TranslationHistoryEntry>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, game_id, speaker_src, speaker_dst, source_text, translated_text, source_mode, chapter_epoch, notes, created_at
             FROM translation_history
             WHERE game_id = ?1
             ORDER BY id DESC
             LIMIT ?2",
        )?;
        let rows = stmt
            .query_map(params![game_id, limit as i64], |row| {
                Ok(TranslationHistoryEntry {
                    id: row.get(0)?,
                    game_id: row.get(1)?,
                    speaker_src: row.get(2)?,
                    speaker_dst: row.get(3)?,
                    source_text: row.get(4)?,
                    translated_text: row.get(5)?,
                    source_mode: row.get(6)?,
                    chapter_epoch: row.get(7)?,
                    notes: row.get(8)?,
                    created_at: row.get(9)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Returns the most recent `limit` lines strictly from `chapter_epoch`, ordered oldest -> newest for prompt injection.
    pub fn list_context_history(
        &self,
        game_id: &str,
        chapter_epoch: i64,
        limit: usize,
    ) -> AppResult<Vec<TranslationHistoryEntry>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, game_id, speaker_src, speaker_dst, source_text, translated_text, source_mode, chapter_epoch, notes, created_at
             FROM translation_history
             WHERE game_id = ?1 AND chapter_epoch = ?2
             ORDER BY id DESC
             LIMIT ?3",
        )?;
        let mut rows = stmt
            .query_map(params![game_id, chapter_epoch, limit as i64], |row| {
                Ok(TranslationHistoryEntry {
                    id: row.get(0)?,
                    game_id: row.get(1)?,
                    speaker_src: row.get(2)?,
                    speaker_dst: row.get(3)?,
                    source_text: row.get(4)?,
                    translated_text: row.get(5)?,
                    source_mode: row.get(6)?,
                    chapter_epoch: row.get(7)?,
                    notes: row.get(8)?,
                    created_at: row.get(9)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows.reverse();
        Ok(rows)
    }

    pub fn clear_translation_history(&self, game_id: &str) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "DELETE FROM translation_history WHERE game_id = ?1",
            params![game_id],
        )?;
        Ok(())
    }

    pub fn get_game_translator_cfg_json(&self, game_id: &str) -> AppResult<String> {
        let conn = self.lock()?;
        let val: Option<String> = conn
            .query_row(
                "SELECT translator_cfg_json FROM games WHERE id = ?1",
                params![game_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(val.unwrap_or_else(|| "{}".into()))
    }

    pub fn save_game_translator_cfg_json(&self, game_id: &str, json: &str) -> AppResult<()> {
        let now = now_unix();
        let conn = self.lock()?;
        conn.execute(
            "UPDATE games SET translator_cfg_json = ?2, updated_at = ?3 WHERE id = ?1",
            params![game_id, json, now],
        )?;
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TranslatorSettings {
    pub backend: String, // "openai" | "local_llama" | "local_onnx"
    pub openai_base_url: String,
    pub openai_model: String,
    pub openai_temperature: f32,
    pub openai_timeout_ms: u64,
    pub openai_enable_vision: bool,
    pub llama_model_path: String,
    pub llama_force_cpu: bool,
    pub llama_port: u16,
    pub llama_ctx_size: u32,
    pub llama_threads: u32,
    pub onnx_src_lang: String,
    pub onnx_tgt_lang: String,
    pub trigger_mode: String, // "hotkey" | "auto"
    pub hotkey_translate: String,
    pub hotkey_quick_area: String,
    pub debounce_ms: u64,
    pub context_window_size: usize,
    pub enable_notes_in_dialogue: bool,
    pub clipboard_watch_enabled: bool,
    pub overlay_opacity: f32,
    pub overlay_font_size: u32,
    pub overlay_bilingual: bool,
    pub overlay_show_notes: bool,
    pub overlay_always_on_top: bool,
    pub overlay_click_through: bool,
}

impl Default for TranslatorSettings {
    fn default() -> Self {
        Self {
            backend: "openai".into(),
            openai_base_url: "https://api.deepseek.com/v1".into(),
            openai_model: "deepseek-chat".into(),
            openai_temperature: 0.3,
            openai_timeout_ms: 30_000,
            openai_enable_vision: false,
            llama_model_path: String::new(),
            llama_force_cpu: true,
            llama_port: 18432,
            llama_ctx_size: 2048,
            llama_threads: 4,
            onnx_src_lang: "jpn_Jpan".into(),
            onnx_tgt_lang: "zho_Hans".into(),
            trigger_mode: "hotkey".into(),
            hotkey_translate: "Ctrl+Shift+T".into(),
            hotkey_quick_area: "Ctrl+Shift+S".into(),
            debounce_ms: 300,
            context_window_size: 15,
            enable_notes_in_dialogue: false,
            clipboard_watch_enabled: false,
            overlay_opacity: 0.82,
            overlay_font_size: 18,
            overlay_bilingual: true,
            overlay_show_notes: true,
            overlay_always_on_top: true,
            overlay_click_through: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GlossaryEntry {
    pub id: i64,
    pub game_id: String,
    pub source_term: String,
    pub target_term: String,
    pub category: String,
    pub status: String, // "auto" | "locked"
    pub notes: String,
    pub hit_count: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpsertGlossaryInput {
    pub game_id: String,
    pub source_term: String,
    pub target_term: String,
    pub category: String,
    pub status: String,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranslationHistoryEntry {
    pub id: i64,
    pub game_id: String,
    pub speaker_src: Option<String>,
    pub speaker_dst: Option<String>,
    pub source_text: String,
    pub translated_text: String,
    pub source_mode: String,
    pub chapter_epoch: i64,
    pub notes: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppendHistoryInput {
    pub game_id: String,
    pub speaker_src: Option<String>,
    pub speaker_dst: Option<String>,
    pub source_text: String,
    pub translated_text: String,
    pub source_mode: String,
    pub chapter_epoch: i64,
    pub notes: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn initializes_schema_and_shared_prefixes() {
        let tmp = TempDir::new().unwrap();
        let paths = AppPaths::from_base(tmp.path());
        paths.ensure_dirs().unwrap();
        let db = Database::open(&paths).unwrap();

        let prefixes = db.list_prefixes().unwrap();
        assert_eq!(prefixes.len(), 2);
        assert!(prefixes.iter().any(|p| p.id == "shared-ja" && p.locale == "ja_JP.UTF-8"));
        assert!(prefixes.iter().any(|p| p.id == "shared-zh" && p.locale == "zh_CN.UTF-8"));

        let settings = db
            .update_app_settings(&AppSettingsPatch {
                proxy_mode: Some(ProxyMode::Custom),
                proxy_url: Some("http://127.0.0.1:7897".into()),
                default_extract_dir: Some("/tmp/games".into()),
            })
            .unwrap();
        assert_eq!(settings.proxy_url, "http://127.0.0.1:7897");

        // Test dedicated prefix & winetricks tracking
        let dp = db
            .create_dedicated_prefix("g1", "测试游戏", "ja_JP.UTF-8", "/tmp/pfx/g1")
            .unwrap();
        assert!(!dp.is_shared);
        db.record_prefix_winetricks(&dp.id, &["vcrun2022".into(), "lavfilters".into()])
            .unwrap();
        let dp2 = db.get_prefix(&dp.id).unwrap().unwrap();
        assert_eq!(dp2.winetricks, vec!["vcrun2022", "lavfilters"]);

        // Test mtool_profiles CRUD
        let prof = db
            .create_mtool_profile(&CreateMtoolProfileInput {
                name: "外置 MTool".into(),
                tool_kind: "mtool".into(),
                exe_path: "/opt/mtool/Tool.exe".into(),
                pe_arch: "x64".into(),
                default_args: vec![],
                is_default: true,
            })
            .unwrap();
        assert!(prof.is_default);
        assert_eq!(db.list_mtool_profiles().unwrap().len(), 1);
        db.delete_mtool_profile(&prof.id).unwrap();
        assert!(db.list_mtool_profiles().unwrap().is_empty());

        // Test archive_passwords CRUD, batch dedup, and hit sorting
        db.add_archive_password("pass-a", "备注A").unwrap();
        let added = db
            .batch_add_archive_passwords("pass-a # 重复\npass-b # 常用站\n\npass-c\n")
            .unwrap();
        assert_eq!(added, 2);
        db.record_password_hit("pass-c").unwrap();
        db.record_password_hit("pass-c").unwrap();
        let pwds = db.list_archive_passwords().unwrap();
        assert_eq!(pwds.len(), 3);
        assert_eq!(pwds[0].password, "pass-c");
        assert_eq!(pwds[0].hit_count, 2);
        db.delete_archive_password(pwds[0].id).unwrap();
        assert_eq!(db.list_archive_passwords().unwrap().len(), 2);

        // Test embedded_mtool_exe set and clear linkage
        let (game, is_new) = db
            .upsert_game(&UpsertGameInput {
                title: "内置工具测试".into(),
                root_dir: "/tmp/game-mtool".into(),
                exe_path: "/tmp/game-mtool/Game.exe".into(),
                pe_arch: "x64".into(),
                engine_id: "rpgm_mv_mz".into(),
                engine_label: "RPG Maker MV / MZ".into(),
                detected_locale: "ja_JP.UTF-8".into(),
                runner_mode: "proton".into(),
                prefix_id: Some("shared-ja".into()),
                has_embedded_mtool: false,
                embedded_mtool_exe: None,
                has_trs_data_bin: false,
                has_manual_trans: false,
                save_dirs: vec![],
            })
            .unwrap();
        assert!(is_new);
        assert!(!game.has_embedded_mtool);
        let updated = db
            .update_game_config(
                &game.id,
                &GameConfigPatch {
                    embedded_mtool_exe: Some(Some("/tmp/game-mtool/MyTool.exe".into())),
                    prefer_mtool_launch: Some(true),
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(updated.has_embedded_mtool);
        assert_eq!(
            updated.embedded_mtool_exe.as_deref(),
            Some("/tmp/game-mtool/MyTool.exe")
        );
        assert!(updated.prefer_mtool_launch);

        let cleared = db
            .update_game_config(
                &game.id,
                &GameConfigPatch {
                    embedded_mtool_exe: Some(None),
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(!cleared.has_embedded_mtool);
        assert!(cleared.embedded_mtool_exe.is_none());
        assert!(!cleared.prefer_mtool_launch);

        // Test translator settings clamping & persistence
        let ts = db
            .save_translator_settings(&TranslatorSettings {
                context_window_size: 99,
                overlay_opacity: 0.01,
                backend: "local_llama".into(),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(ts.context_window_size, 30);
        assert!((ts.overlay_opacity - 0.15).abs() < 0.001);
        assert_eq!(db.get_translator_settings().unwrap().backend, "local_llama");

        // Test glossary lock protection: auto must NEVER overwrite locked
        db.upsert_glossary_term(&UpsertGlossaryInput {
            game_id: game.id.clone(),
            source_term: "アリス".into(),
            target_term: "艾莉丝".into(),
            category: "person".into(),
            status: "locked".into(),
            notes: "主角".into(),
        })
        .unwrap();
        let after_auto = db
            .upsert_glossary_term(&UpsertGlossaryInput {
                game_id: game.id.clone(),
                source_term: "アリス".into(),
                target_term: "爱丽丝".into(),
                category: "person".into(),
                status: "auto".into(),
                notes: "".into(),
            })
            .unwrap();
        assert_eq!(after_auto.status, "locked");
        assert_eq!(after_auto.target_term, "艾莉丝");

        // Test chapter epoch isolation
        let ep0 = db.get_current_chapter_epoch(&game.id).unwrap();
        db.append_translation_history(&AppendHistoryInput {
            game_id: game.id.clone(),
            speaker_src: Some("アリス".into()),
            speaker_dst: Some("艾莉丝".into()),
            source_text: "おはよう".into(),
            translated_text: "早上好".into(),
            source_mode: "clipboard".into(),
            chapter_epoch: ep0,
            notes: "".into(),
        })
        .unwrap();
        let ep1 = db.bump_chapter_epoch(&game.id).unwrap();
        assert_eq!(ep1, ep0 + 1);
        assert!(db.list_context_history(&game.id, ep1, 10).unwrap().is_empty());
        assert_eq!(db.list_translation_history(&game.id, 10).unwrap().len(), 1);
    }
}
