PRAGMA foreign_keys = ON;
PRAGMA journal_mode = WAL;

CREATE TABLE IF NOT EXISTS scan_roots (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    path            TEXT NOT NULL UNIQUE,
    recursive       INTEGER NOT NULL DEFAULT 1,
    auto_watch      INTEGER NOT NULL DEFAULT 0,
    last_scanned_at INTEGER
);

CREATE TABLE IF NOT EXISTS runtimes (
    id              TEXT PRIMARY KEY,
    kind            TEXT NOT NULL,
    name            TEXT NOT NULL,
    version         TEXT NOT NULL,
    install_path    TEXT NOT NULL,
    source_url      TEXT,
    sha256          TEXT,
    size_bytes      INTEGER NOT NULL DEFAULT 0,
    is_default      INTEGER NOT NULL DEFAULT 0,
    installed_at    INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS prefixes (
    id              TEXT PRIMARY KEY,
    name            TEXT NOT NULL,
    path            TEXT NOT NULL UNIQUE,
    locale          TEXT NOT NULL DEFAULT 'ja_JP.UTF-8',
    is_shared       INTEGER NOT NULL DEFAULT 1,
    proton_runtime  TEXT REFERENCES runtimes(id) ON DELETE SET NULL,
    fonts_linked    INTEGER NOT NULL DEFAULT 0,
    created_at      INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS games (
    id                  TEXT PRIMARY KEY,
    title               TEXT NOT NULL,
    sort_title          TEXT,
    root_dir            TEXT NOT NULL UNIQUE,
    exe_path            TEXT NOT NULL,
    pe_arch             TEXT NOT NULL DEFAULT 'unknown',
    engine_id           TEXT NOT NULL,
    engine_label        TEXT NOT NULL,
    detected_locale     TEXT NOT NULL DEFAULT 'ja_JP.UTF-8',
    runner_mode         TEXT NOT NULL DEFAULT 'proton',
    prefix_id           TEXT REFERENCES prefixes(id) ON DELETE SET NULL,
    runtime_override    TEXT REFERENCES runtimes(id) ON DELETE SET NULL,
    cover_path          TEXT,
    has_embedded_mtool  INTEGER NOT NULL DEFAULT 0,
    embedded_mtool_exe  TEXT,
    has_trs_data_bin    INTEGER NOT NULL DEFAULT 0,
    has_manual_trans    INTEGER NOT NULL DEFAULT 0,
    prefer_mtool_launch INTEGER NOT NULL DEFAULT 0,
    env_overrides_json  TEXT NOT NULL DEFAULT '{}',
    launch_args_json    TEXT NOT NULL DEFAULT '[]',
    save_dirs_json      TEXT NOT NULL DEFAULT '[]',
    tags_json           TEXT NOT NULL DEFAULT '[]',
    translator_cfg_json TEXT NOT NULL DEFAULT '{}',
    play_time_seconds   INTEGER NOT NULL DEFAULT 0,
    last_played_at      INTEGER,
    created_at          INTEGER NOT NULL,
    updated_at          INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS mtool_profiles (
    id              TEXT PRIMARY KEY,
    name            TEXT NOT NULL,
    tool_kind       TEXT NOT NULL,
    exe_path        TEXT NOT NULL,
    pe_arch         TEXT NOT NULL DEFAULT 'unknown',
    default_args    TEXT NOT NULL DEFAULT '[]',
    is_default      INTEGER NOT NULL DEFAULT 0,
    created_at      INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS translation_glossary (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    game_id         TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    source_term     TEXT NOT NULL,
    target_term     TEXT NOT NULL,
    category        TEXT NOT NULL DEFAULT 'person',
    status          TEXT NOT NULL DEFAULT 'auto',
    notes           TEXT NOT NULL DEFAULT '',
    hit_count       INTEGER NOT NULL DEFAULT 0,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL,
    UNIQUE(game_id, source_term)
);

CREATE TABLE IF NOT EXISTS translation_history (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    game_id         TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    speaker_src     TEXT,
    speaker_dst     TEXT,
    source_text     TEXT NOT NULL,
    translated_text TEXT NOT NULL,
    source_mode     TEXT NOT NULL DEFAULT 'ocr',
    chapter_epoch   INTEGER NOT NULL DEFAULT 0,
    created_at      INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_trans_history_game_epoch
    ON translation_history(game_id, chapter_epoch, id DESC);

CREATE TABLE IF NOT EXISTS app_settings (
    key             TEXT PRIMARY KEY,
    value_json      TEXT NOT NULL,
    updated_at      INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS archive_passwords (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    password     TEXT NOT NULL UNIQUE,
    note         TEXT NOT NULL DEFAULT '',
    hit_count    INTEGER NOT NULL DEFAULT 0,
    created_at   INTEGER NOT NULL,
    last_used_at INTEGER
);
