import { invoke } from "@tauri-apps/api/core";

export interface SerializedError {
  code: string;
  message: string;
  details?: string;
  missing_runtimes?: string[];
}

export function parseIpcError(err: unknown): SerializedError {
  if (typeof err === "object" && err !== null && "message" in err) {
    const e = err as Partial<SerializedError>;
    return {
      code: e.code ?? "unknown",
      message: String(e.message),
      details: e.details ? String(e.details) : undefined,
      missing_runtimes: e.missing_runtimes,
    };
  }
  return { code: "unknown", message: String(err) };
}

export interface EncodingOption {
  value: string;
  label: string;
}

export interface ArchivePreview {
  archive_path: string;
  archive_format: string;
  engine_used: string;
  detected_encoding: string;
  detected_encoding_label: string;
  applied_encoding: string;
  applied_encoding_label: string;
  confidence: number;
  total_entries: number;
  total_uncompressed_bytes: number;
  suggested_folder_name: string;
  entries: string[];
  dangerous_entries: string[];
  encoding_options: EncodingOption[];
  is_encrypted: boolean;
  password_needed: boolean;
  matched_password: string | null;
  archive_comment: string | null;
}

export interface ExtractResult {
  extracted_dir: string;
  files_extracted: number;
  total_bytes: number;
  used_encoding: string;
  matched_password: string | null;
  engine_used: string;
}

export interface ArchivePasswordEntry {
  id: number;
  password: string;
  note: string;
  hit_count: number;
  created_at: number;
  last_used_at: number | null;
}

export interface ScannedGamePreview {
  game_id: string;
  title: string;
  root_dir: string;
  exe_path: string;
  engine_id: string;
  engine_label: string;
  detected_locale: string;
  has_embedded_mtool: boolean;
  has_trs_data_bin: boolean;
  has_manual_trans: boolean;
  is_new: boolean;
}

export interface ScanSummary {
  root_path: string;
  total_found: number;
  newly_added: number;
  updated: number;
  skipped_dirs: number;
  games: ScannedGamePreview[];
}

export interface GameFilter {
  search?: string;
  engine_id?: string;
  has_localization?: boolean | null;
  localization_kind?: string;
  runner_mode?: string;
  tag?: string;
}

export interface GameSummary {
  id: string;
  title: string;
  root_dir: string;
  exe_path: string;
  pe_arch: string;
  engine_id: string;
  engine_label: string;
  detected_locale: string;
  runner_mode: string;
  prefix_id: string | null;
  cover_path: string | null;
  has_embedded_mtool: boolean;
  embedded_mtool_exe: string | null;
  has_trs_data_bin: boolean;
  has_manual_trans: boolean;
  prefer_mtool_launch: boolean;
  tags: string[];
  play_time_seconds: number;
  last_played_at: number | null;
  created_at: number;
  updated_at: number;
}

export interface GameRecord {
  id: string;
  title: string;
  sort_title: string | null;
  root_dir: string;
  exe_path: string;
  pe_arch: string;
  engine_id: string;
  engine_label: string;
  detected_locale: string;
  runner_mode: string;
  prefix_id: string | null;
  runtime_override: string | null;
  cover_path: string | null;
  has_embedded_mtool: boolean;
  embedded_mtool_exe: string | null;
  has_trs_data_bin: boolean;
  has_manual_trans: boolean;
  prefer_mtool_launch: boolean;
  env_overrides: Record<string, string>;
  launch_args: string[];
  save_dirs: string[];
  tags: string[];
  play_time_seconds: number;
  last_played_at: number | null;
  created_at: number;
  updated_at: number;
}

export interface ExeCandidate {
  path: string;
  rel_path: string;
  arch: string;
  size_bytes: number;
  score: number;
}

export interface PrefixRecord {
  id: string;
  name: string;
  path: string;
  locale: string;
  is_shared: boolean;
  proton_runtime: string | null;
  fonts_linked: boolean;
  winetricks: string[];
  created_at: number;
}

export interface MtoolProfile {
  id: string;
  name: string;
  tool_kind: "mtool" | "lunatranslator" | "custom" | string;
  exe_path: string;
  pe_arch: string;
  default_args: string[];
  is_default: boolean;
  created_at: number;
}

export interface UnityPluginStatus {
  has_bepinex: boolean;
  has_xunity_autotranslator: boolean;
  plugins_dir: string | null;
}

export interface TranslationFileMeta {
  path: string;
  rel_path: string;
  size_bytes: number;
  modified_at: number | null;
}

export interface ManualTransStats {
  total_entries: number;
  translated_entries: number;
  untranslated_entries: number;
  has_meta_key: boolean;
}

export interface TranslationFilesStatus {
  trs_data_bin: TranslationFileMeta | null;
  manual_trans: TranslationFileMeta | null;
  manual_trans_stats: ManualTransStats | null;
}

export interface TranslationBackupEntry {
  backup_id: string;
  created_at: number;
  files: string[];
  total_bytes: number;
}

export interface GameDetail {
  game: GameRecord;
  exe_candidates: ExeCandidate[];
  recipe_tips: string;
  recipe_env: Record<string, string>;
  optional_winetricks: string[];
  available_native_runner: string | null;
  mtool_incompatible_native: boolean;
  has_bundled_renpy_sh: boolean;
  prefixes: PrefixRecord[];
  mtool_profiles: MtoolProfile[];
  embedded_mtool_arch: string | null;
  game_wine_path: string;
  unity_bepinex: UnityPluginStatus;
  translation_files: TranslationFilesStatus;
  translation_backups: TranslationBackupEntry[];
  is_running: boolean;
  log_files: string[];
}

export interface RunnerSwitchCheck {
  allowed_directly: boolean;
  requires_confirmation: boolean;
  warning: string | null;
}

export interface RunnerModeChangeResult {
  applied: boolean;
  check: RunnerSwitchCheck;
  detail: GameDetail | null;
}

export interface GameConfigPatch {
  title?: string;
  exe_path?: string;
  pe_arch?: string;
  detected_locale?: string;
  prefix_id?: string;
  runtime_override?: string | null;
  env_overrides?: Record<string, string>;
  launch_args?: string[];
  tags?: string[];
  prefer_mtool_launch?: boolean;
  embedded_mtool_exe?: string | null;
}

export interface RemoteRuntimeInfo {
  id: string;
  kind: "umu" | "proton" | "font" | "nwjs" | "easyrpg" | "mkxp_z" | "renpy" | string;
  name: string;
  version: string;
  description: string;
  asset_name: string;
  download_url: string;
  checksum_url: string | null;
  checksum_kind: string | null;
  expected_digest: string | null;
  size_bytes: number;
  published_at: string | null;
  installed: boolean;
  is_default: boolean;
  upstream_verified: boolean;
  manual_only: boolean;
  manual_guide_url: string | null;
}

export interface InstalledRuntime {
  id: string;
  kind: string;
  name: string;
  version: string;
  install_path: string;
  source_url: string | null;
  sha256: string | null;
  size_bytes: number;
  is_default: boolean;
  installed_at: number;
}

export interface RuntimeProgressEvent {
  runtime_id: string;
  phase: "downloading" | "verifying" | "extracting" | "completed" | "failed" | string;
  message: string;
  downloaded_bytes: number;
  total_bytes: number;
  speed_bytes_per_sec: number;
}

export interface LaunchOptions {
  with_embedded_mtool?: boolean;
  companion_profile_id?: string | null;
  force_proton?: boolean;
}

export interface LaunchHandle {
  game_id: string;
  pid: number;
  companion_pid: number | null;
  log_path: string;
  runner_used: string;
  game_wine_path: string | null;
  warning: string | null;
}

export interface GameStatusEvent {
  game_id: string;
  status: "running" | "exited" | "failed" | string;
  exit_code: number | null;
  pid: number | null;
  log_path: string | null;
  diagnosis: string | null;
  play_time_added_secs: number;
}

export interface GameLogEvent {
  game_id: string;
  line: string;
  is_stderr: boolean;
}

export type ProxyMode = "direct" | "system" | "custom";

export interface AppSettings {
  proxy_mode: ProxyMode;
  proxy_url: string;
  default_extract_dir: string;
}

export interface AppSettingsPatch {
  proxy_mode?: ProxyMode;
  proxy_url?: string;
  default_extract_dir?: string;
}

export type StorageMode =
  | "app_image_desk"
  | "portable_sibling"
  | "portable_explicit"
  | "dev_local"
  | "standard_xdg";

export interface AppPaths {
  mode: StorageMode;
  mode_label: string;
  portable_root: string | null;
  config_dir: string;
  config_file: string;
  data_dir: string;
  state_dir: string;
  webview_dir: string;
  db_path: string;
  user_recipes_dir: string;
  runtimes_dir: string;
  fonts_dir: string;
  ocr_models_dir: string;
  prefixes_dir: string;
  covers_dir: string;
  backups_dir: string;
  logs_dir: string;
  cache_dir: string;
  downloads_dir: string;
  extract_tmp_dir: string;
  launch_configs_dir: string;
  legacy_xdg_db_detected: string | null;
}

export const api = {
  previewArchive: (
    archivePath: string,
    encodingOverride?: string | null,
    password?: string | null,
    autoTryPasswords = true
  ) =>
    invoke<ArchivePreview>("preview_archive", {
      archivePath,
      encodingOverride: encodingOverride ?? null,
      password: password ?? null,
      autoTryPasswords,
    }),
  extractArchive: (
    archivePath: string,
    destDir: string,
    encoding: string,
    password?: string | null,
    autoTryPasswords = true,
    savePasswordOnSuccess = true
  ) =>
    invoke<ExtractResult>("extract_archive", {
      archivePath,
      destDir,
      encoding,
      password: password ?? null,
      autoTryPasswords,
      savePasswordOnSuccess,
    }),
  listArchivePasswords: () => invoke<ArchivePasswordEntry[]>("list_archive_passwords"),
  addArchivePassword: (password: string, note: string) =>
    invoke<ArchivePasswordEntry>("add_archive_password", { password, note }),
  batchAddArchivePasswords: (rawText: string) =>
    invoke<number>("batch_add_archive_passwords", { rawText }),
  deleteArchivePassword: (id: number) => invoke<void>("delete_archive_password", { id }),
  scanDirectory: (rootPath: string, recursive: boolean) =>
    invoke<ScanSummary>("scan_directory", { rootPath, recursive }),
  listGames: (filter?: GameFilter) =>
    invoke<GameSummary[]>("list_games", { filter: filter ?? null }),
  getGameDetail: (gameId: string) => invoke<GameDetail>("get_game_detail", { gameId }),
  updateGameConfig: (gameId: string, patch: GameConfigPatch) =>
    invoke<GameDetail>("update_game_config", { gameId, patch }),
  setGameRunnerMode: (gameId: string, runnerMode: string, confirmed: boolean) =>
    invoke<RunnerModeChangeResult>("set_game_runner_mode", { gameId, runnerMode, confirmed }),
  switchToDedicatedPrefix: (gameId: string) =>
    invoke<GameDetail>("switch_to_dedicated_prefix", { gameId }),
  runWinetricks: (gameId: string, verbs: string[]) =>
    invoke<string[]>("run_winetricks", { gameId, verbs }),
  setGameCover: (gameId: string, imagePath: string) =>
    invoke<GameDetail>("set_game_cover", { gameId, imagePath }),
  extractGameCover: (gameId: string) => invoke<GameDetail>("extract_game_cover", { gameId }),
  getCoverDataUrl: (coverPath: string) => invoke<string>("get_cover_data_url", { coverPath }),
  deleteGame: (gameId: string) => invoke<void>("delete_game", { gameId }),
  listGameLogs: (gameId: string) => invoke<string[]>("list_game_logs", { gameId }),
  readLogFile: (logPath: string) => invoke<string>("read_log_file", { logPath }),
  listAvailableRuntimes: () => invoke<RemoteRuntimeInfo[]>("list_available_runtimes"),
  listInstalledRuntimes: () => invoke<InstalledRuntime[]>("list_installed_runtimes"),
  installRuntime: (runtimeId: string) =>
    invoke<InstalledRuntime>("install_runtime", { runtimeId }),
  registerLocalRuntime: (kind: string, name: string, version: string, path: string) =>
    invoke<InstalledRuntime>("register_local_runtime", { kind, name, version, path }),
  setDefaultRuntime: (runtimeId: string) =>
    invoke<void>("set_default_runtime", { runtimeId }),
  uninstallRuntime: (runtimeId: string) =>
    invoke<void>("uninstall_runtime", { runtimeId }),
  listMtoolProfiles: () => invoke<MtoolProfile[]>("list_mtool_profiles"),
  createMtoolProfile: (
    name: string,
    toolKind: string,
    exePath: string,
    defaultArgs: string[],
    isDefault: boolean
  ) =>
    invoke<MtoolProfile>("create_mtool_profile", {
      name,
      toolKind,
      exePath,
      defaultArgs,
      isDefault,
    }),
  deleteMtoolProfile: (profileId: string) =>
    invoke<void>("delete_mtool_profile", { profileId }),
  setDefaultMtoolProfile: (profileId: string) =>
    invoke<void>("set_default_mtool_profile", { profileId }),
  getTranslationFilesStatus: (gameId: string) =>
    invoke<TranslationFilesStatus>("get_translation_files_status", { gameId }),
  backupTranslationFiles: (gameId: string) =>
    invoke<TranslationBackupEntry>("backup_translation_files", { gameId }),
  listTranslationBackups: (gameId: string) =>
    invoke<TranslationBackupEntry[]>("list_translation_backups", { gameId }),
  restoreTranslationBackup: (gameId: string, backupId: string) =>
    invoke<string[]>("restore_translation_backup", { gameId, backupId }),
  getWinePath: (linuxPath: string) => invoke<string>("get_wine_path", { linuxPath }),
  launchGame: (gameId: string, options?: LaunchOptions) =>
    invoke<LaunchHandle>("launch_game", { gameId, options: options ?? null }),
  stopGame: (gameId: string) => invoke<void>("stop_game", { gameId }),
  getRunningGames: () => invoke<string[]>("get_running_games"),
  getSettings: () => invoke<AppSettings>("get_settings"),
  updateSettings: (patch: AppSettingsPatch) => invoke<AppSettings>("update_settings", { patch }),
  getStoragePaths: () => invoke<AppPaths>("get_storage_paths"),
};

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB"];
  let val = bytes;
  let idx = 0;
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024;
    idx += 1;
  }
  return `${val.toFixed(idx === 0 ? 0 : 1)} ${units[idx]}`;
}

export function formatPlayTime(secs: number): string {
  if (secs <= 0) return "尚未游玩";
  if (secs < 60) return `不到 1 分钟`;
  const mins = Math.floor(secs / 60);
  if (mins < 60) return `${mins} 分钟`;
  const hrs = (secs / 3600).toFixed(1);
  return `${hrs} 小时`;
}

export function formatDateTime(unixSecs: number | null): string {
  if (!unixSecs) return "未知";
  return new Date(unixSecs * 1000).toLocaleString("zh-CN", {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function localeLabel(locale: string): string {
  switch (locale) {
    case "ja_JP.UTF-8":
      return "日区 (ja_JP)";
    case "zh_CN.UTF-8":
      return "中区 (zh_CN)";
    case "en_US.UTF-8":
      return "英文 (en_US)";
    default:
      return locale;
  }
}

export function runnerModeLabel(mode: string): string {
  switch (mode) {
    case "proton":
      return "GE-Proton";
    case "native_nwjs":
      return "原生 NW.js";
    case "native_easyrpg":
      return "原生 EasyRPG";
    case "native_mkxp_z":
      return "原生 mkxp-z";
    case "native_renpy":
      return "原生 Ren'Py";
    default:
      return mode;
  }
}

export function runtimeKindLabel(kind: string): string {
  switch (kind) {
    case "umu":
      return "启动调度器（umu-launcher）";
    case "proton":
      return "兼容层（GE-Proton）";
    case "font":
      return "开源中日文字体（Noto Sans CJK）";
    case "nwjs":
      return "原生引擎（NW.js）";
    case "easyrpg":
      return "原生引擎（EasyRPG Player）";
    case "mkxp_z":
      return "原生引擎（mkxp-z）";
    case "renpy":
      return "原生引擎（Ren'Py SDK）";
    default:
      return kind;
  }
}
