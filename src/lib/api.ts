import { invoke } from "@tauri-apps/api/core";

export interface SerializedError {
  code: string;
  message: string;
  missing_runtimes?: string[];
}

export function parseIpcError(err: unknown): SerializedError {
  if (typeof err === "object" && err !== null && "message" in err) {
    const e = err as Partial<SerializedError>;
    return {
      code: e.code ?? "unknown",
      message: String(e.message),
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
}

export interface ExtractResult {
  extracted_dir: string;
  files_extracted: number;
  total_bytes: number;
  used_encoding: string;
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
  runner_mode?: string;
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
  created_at: number;
}

export interface GameDetail {
  game: GameRecord;
  exe_candidates: ExeCandidate[];
  recipe_tips: string;
  recipe_env: Record<string, string>;
  prefixes: PrefixRecord[];
  is_running: boolean;
  log_files: string[];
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
}

export interface RemoteRuntimeInfo {
  id: string;
  kind: "umu" | "proton" | "font" | string;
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

export interface LaunchHandle {
  game_id: string;
  pid: number;
  log_path: string;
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

export interface AppPaths {
  config_dir: string;
  config_file: string;
  data_dir: string;
  db_path: string;
  user_recipes_dir: string;
  runtimes_dir: string;
  fonts_dir: string;
  ocr_models_dir: string;
  prefixes_dir: string;
  covers_dir: string;
  logs_dir: string;
  cache_dir: string;
  downloads_dir: string;
  extract_tmp_dir: string;
  launch_configs_dir: string;
}

export const api = {
  previewArchive: (archivePath: string, encodingOverride?: string | null) =>
    invoke<ArchivePreview>("preview_archive", {
      archivePath,
      encodingOverride: encodingOverride ?? null,
    }),
  extractArchive: (archivePath: string, destDir: string, encoding: string) =>
    invoke<ExtractResult>("extract_archive", { archivePath, destDir, encoding }),
  scanDirectory: (rootPath: string, recursive: boolean) =>
    invoke<ScanSummary>("scan_directory", { rootPath, recursive }),
  listGames: (filter?: GameFilter) =>
    invoke<GameSummary[]>("list_games", { filter: filter ?? null }),
  getGameDetail: (gameId: string) => invoke<GameDetail>("get_game_detail", { gameId }),
  updateGameConfig: (gameId: string, patch: GameConfigPatch) =>
    invoke<GameDetail>("update_game_config", { gameId, patch }),
  deleteGame: (gameId: string) => invoke<void>("delete_game", { gameId }),
  listGameLogs: (gameId: string) => invoke<string[]>("list_game_logs", { gameId }),
  readLogFile: (logPath: string) => invoke<string>("read_log_file", { logPath }),
  listAvailableRuntimes: () => invoke<RemoteRuntimeInfo[]>("list_available_runtimes"),
  listInstalledRuntimes: () => invoke<InstalledRuntime[]>("list_installed_runtimes"),
  installRuntime: (runtimeId: string) =>
    invoke<InstalledRuntime>("install_runtime", { runtimeId }),
  setDefaultRuntime: (runtimeId: string) =>
    invoke<void>("set_default_runtime", { runtimeId }),
  uninstallRuntime: (runtimeId: string) =>
    invoke<void>("uninstall_runtime", { runtimeId }),
  launchGame: (gameId: string) => invoke<LaunchHandle>("launch_game", { gameId }),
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
