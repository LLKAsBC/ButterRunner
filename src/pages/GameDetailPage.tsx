import { useState, useEffect } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { openPath } from "@tauri-apps/plugin-opener";
import {
  ArrowLeft,
  Play,
  Square,
  ChevronDown,
  ChevronRight,
  FolderOpen,
  Trash2,
  Save,
  Languages,
  AlertTriangle,
  FileText,
  CheckCircle2,
  Plus,
  Copy,
  Image as ImageIcon,
  ShieldAlert,
  ArchiveRestore,
  Box,
  Wrench,
  Gamepad2,
  Tag,
  X,
  Loader2,
} from "lucide-react";
import {
  api,
  parseIpcError,
  GameDetail,
  GameLogEvent,
  GameStatusEvent,
  LaunchOptions,
  formatBytes,
  formatDateTime,
  formatPlayTime,
  localeLabel,
  runnerModeLabel,
} from "../lib/api";
import { GameTranslatorPanel } from "../components/GameTranslatorPanel";
import { GameBackupPanel } from "../components/GameBackupPanel";

interface GameDetailPageProps {
  gameId: string;
  isRunning: boolean;
  liveLogs: GameLogEvent[];
  lastStatus: GameStatusEvent | null;
  onBack: () => void;
  onLaunchGame: (gameId: string, options?: LaunchOptions) => void;
  onStopGame: (gameId: string) => void;
  onDeleted: () => void;
}

const COMMON_WINETRICKS = [
  { verb: "vcrun2022", label: "VC++ 2022 运行库" },
  { verb: "d3dcompiler_47", label: "D3DCompiler 47" },
  { verb: "lavfilters", label: "LAV Filters 解码器" },
  { verb: "quartz", label: "Quartz 影音组件" },
];

export function GameDetailPage({
  gameId,
  isRunning,
  liveLogs,
  lastStatus,
  onBack,
  onLaunchGame,
  onStopGame,
  onDeleted,
}: GameDetailPageProps) {
  const [detail, setDetail] = useState<GameDetail | null>(null);
  const [coverSrc, setCoverSrc] = useState<string | null>(null);
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  // Editable advanced fields
  const [title, setTitle] = useState("");
  const [exePath, setExePath] = useState("");
  const [locale, setLocale] = useState("ja_JP.UTF-8");
  const [prefixId, setPrefixId] = useState("shared-ja");
  const [launchArgsText, setLaunchArgsText] = useState("");
  const [envRows, setEnvRows] = useState<Array<{ key: string; value: string }>>([]);

  // Tags
  const [newTag, setNewTag] = useState("");

  // MTool companion selection
  const [selectedProfileId, setSelectedProfileId] = useState<string>("");

  // Runner switch confirmation dialog (localization protection)
  const [runnerConfirm, setRunnerConfirm] = useState<{
    targetMode: string;
    warning: string;
  } | null>(null);

  // Winetricks busy state
  const [wtBusy, setWtBusy] = useState<string | null>(null);

  // Log viewer
  const [showLogViewer, setShowLogViewer] = useState(false);
  const [selectedLogPath, setSelectedLogPath] = useState<string | null>(null);
  const [fileLogContent, setFileLogContent] = useState<string>("");

  function showNotice(msg: string) {
    setNotice(msg);
    setTimeout(() => setNotice(null), 2800);
  }

  async function refresh() {
    try {
      const d = await api.getGameDetail(gameId);
      setDetail(d);
      setTitle(d.game.title);
      setExePath(d.game.exe_path);
      setLocale(d.game.detected_locale);
      setPrefixId(d.game.prefix_id ?? "shared-ja");
      setLaunchArgsText(d.game.launch_args.join(" "));
      setEnvRows(Object.entries(d.game.env_overrides).map(([key, value]) => ({ key, value })));
      if (d.log_files.length > 0 && !selectedLogPath) {
        setSelectedLogPath(d.log_files[0]);
      }
      if (!selectedProfileId && d.mtool_profiles.length > 0) {
        const def = d.mtool_profiles.find((p) => p.is_default) ?? d.mtool_profiles[0];
        setSelectedProfileId(def.id);
      }
      if (d.game.cover_path) {
        api
          .getCoverDataUrl(d.game.cover_path)
          .then(setCoverSrc)
          .catch(() => setCoverSrc(null));
      } else {
        setCoverSrc(null);
      }
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  useEffect(() => {
    refresh();
  }, [gameId]);

  useEffect(() => {
    if (lastStatus && lastStatus.game_id === gameId && lastStatus.status !== "running") {
      refresh();
      if (lastStatus.log_path) {
        setSelectedLogPath(lastStatus.log_path);
      }
    }
  }, [lastStatus, gameId]);

  async function handleSaveAdvanced() {
    setError(null);
    try {
      const envObj: Record<string, string> = {};
      for (const row of envRows) {
        const k = row.key.trim();
        if (k) envObj[k] = row.value;
      }
      const args = launchArgsText
        .split(/\s+/)
        .map((s) => s.trim())
        .filter(Boolean);

      const cand = detail?.exe_candidates.find((c) => c.path === exePath);
      const updated = await api.updateGameConfig(gameId, {
        title,
        exe_path: exePath,
        pe_arch: cand?.arch ?? detail?.game.pe_arch,
        detected_locale: locale,
        prefix_id: prefixId,
        launch_args: args,
        env_overrides: envObj,
      });
      setDetail(updated);
      showNotice("高级配置已保存");
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function handleRunnerModeChange(targetMode: string, confirmed = false) {
    setError(null);
    try {
      const res = await api.setGameRunnerMode(gameId, targetMode, confirmed);
      if (!res.applied && res.check.requires_confirmation && res.check.warning) {
        setRunnerConfirm({ targetMode, warning: res.check.warning });
        return;
      }
      setRunnerConfirm(null);
      if (res.detail) {
        setDetail(res.detail);
        showNotice(`运行引擎已切换为：${runnerModeLabel(targetMode)}`);
      }
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function handleTogglePreferMtool(checked: boolean) {
    try {
      const updated = await api.updateGameConfig(gameId, { prefer_mtool_launch: checked });
      setDetail(updated);
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function handlePickEmbeddedMtool() {
    if (!detail) return;
    setError(null);
    const selected = await open({
      multiple: false,
      defaultPath: detail.game.root_dir,
      filters: [{ name: "Windows 可执行文件", extensions: ["exe"] }],
    });
    if (typeof selected === "string" && selected) {
      try {
        const updated = await api.updateGameConfig(gameId, { embedded_mtool_exe: selected });
        setDetail(updated);
        showNotice("已指定游戏目录内置 MTool");
      } catch (e) {
        setError(parseIpcError(e).message);
      }
    }
  }

  async function handleClearEmbeddedMtool() {
    setError(null);
    try {
      const updated = await api.updateGameConfig(gameId, { embedded_mtool_exe: null });
      setDetail(updated);
      showNotice("已清除内置 MTool 指定");
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function handleCopyWinePath(winePath: string) {
    try {
      await navigator.clipboard.writeText(winePath);
      showNotice("已复制游戏 Wine 路径（Z:\\...）到剪贴板");
    } catch {
      setError("无法自动写入剪贴板，请手动复制：" + winePath);
    }
  }

  async function handleLaunchWithCompanion(useEmbedded: boolean) {
    if (useEmbedded) {
      onLaunchGame(gameId, { with_embedded_mtool: true, force_proton: true });
    } else if (selectedProfileId) {
      onLaunchGame(gameId, { companion_profile_id: selectedProfileId, force_proton: true });
    }
  }

  async function handlePickCustomCover() {
    const selected = await open({
      multiple: false,
      filters: [{ name: "封面图片", extensions: ["png", "jpg", "jpeg", "webp", "ico", "bmp"] }],
    });
    if (typeof selected === "string" && selected) {
      try {
        const updated = await api.setGameCover(gameId, selected);
        setDetail(updated);
        if (updated.game.cover_path) {
          setCoverSrc(await api.getCoverDataUrl(updated.game.cover_path));
        }
        showNotice("封面已更新");
      } catch (e) {
        setError(parseIpcError(e).message);
      }
    }
  }

  async function handleExtractCover() {
    setError(null);
    try {
      const updated = await api.extractGameCover(gameId);
      setDetail(updated);
      if (updated.game.cover_path) {
        setCoverSrc(await api.getCoverDataUrl(updated.game.cover_path));
      }
      showNotice("已自动提取封面/图标");
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function handleAddTag() {
    const t = newTag.trim();
    if (!t || !detail) return;
    if (detail.game.tags.includes(t)) {
      setNewTag("");
      return;
    }
    try {
      const updated = await api.updateGameConfig(gameId, { tags: [...detail.game.tags, t] });
      setDetail(updated);
      setNewTag("");
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function handleRemoveTag(tag: string) {
    if (!detail) return;
    try {
      const updated = await api.updateGameConfig(gameId, {
        tags: detail.game.tags.filter((x) => x !== tag),
      });
      setDetail(updated);
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function handleSwitchDedicatedPrefix() {
    setError(null);
    try {
      const updated = await api.switchToDedicatedPrefix(gameId);
      setDetail(updated);
      setPrefixId(updated.game.prefix_id ?? "");
      showNotice("已切换到独立沙盒，不影响其他共享游戏");
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function handleRunWinetricks(verb: string) {
    setError(null);
    setWtBusy(verb);
    try {
      await api.runWinetricks(gameId, [verb]);
      await refresh();
      showNotice(`已安装依赖组件：${verb}`);
    } catch (e) {
      setError(parseIpcError(e).message);
    } finally {
      setWtBusy(null);
    }
  }

  async function handleBackupTranslation() {
    setError(null);
    try {
      await api.backupTranslationFiles(gameId);
      await refresh();
      showNotice("翻译文件已备份");
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function handleRestoreTranslation(backupId: string) {
    setError(null);
    try {
      await api.restoreTranslationBackup(gameId, backupId);
      await refresh();
      showNotice("翻译文件已恢复（已自动留存恢复前备份）");
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function handleDelete() {
    try {
      await api.deleteGame(gameId);
      onDeleted();
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function handleOpenLogFile(path: string) {
    setSelectedLogPath(path);
    setShowLogViewer(true);
    try {
      const txt = await api.readLogFile(path);
      setFileLogContent(txt);
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  if (!detail) {
    return (
      <div className="space-y-4">
        <button
          type="button"
          onClick={onBack}
          className="inline-flex items-center gap-1.5 text-sm text-slate-400 hover:text-slate-100"
        >
          <ArrowLeft className="h-4 w-4" />
          <span>返回游戏库</span>
        </button>
        {error ? (
          <div className="rounded-lg border border-rose-500/40 bg-rose-500/10 p-4 text-sm text-rose-200">
            {error}
          </div>
        ) : (
          <p className="text-sm text-slate-400">正在加载游戏详情…</p>
        )}
      </div>
    );
  }

  const g = detail.game;
  const currentPrefix = detail.prefixes.find((p) => p.id === g.prefix_id);
  const hasLocFiles = Boolean(
    detail.translation_files.trs_data_bin || detail.translation_files.manual_trans
  );
  const selectedProfile = detail.mtool_profiles.find((p) => p.id === selectedProfileId);
  const archMismatchExternal =
    selectedProfile &&
    g.pe_arch !== "unknown" &&
    selectedProfile.pe_arch !== "unknown" &&
    g.pe_arch !== selectedProfile.pe_arch;
  const archMismatchEmbedded =
    g.has_embedded_mtool &&
    detail.embedded_mtool_arch &&
    g.pe_arch !== "unknown" &&
    detail.embedded_mtool_arch !== "unknown" &&
    g.pe_arch !== detail.embedded_mtool_arch;

  const primaryLaunchClick = () => {
    if (g.has_embedded_mtool && g.prefer_mtool_launch && g.runner_mode === "proton") {
      onLaunchGame(g.id, { with_embedded_mtool: true, force_proton: true });
    } else {
      onLaunchGame(g.id);
    }
  };

  return (
    <div className="space-y-6">
      <div className="flex items-center justify-between gap-3">
        <button
          type="button"
          onClick={onBack}
          className="inline-flex items-center gap-1.5 rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-sm text-slate-200 transition hover:bg-slate-700"
        >
          <ArrowLeft className="h-4 w-4" />
          <span>返回游戏库</span>
        </button>

        <button
          type="button"
          onClick={handleDelete}
          disabled={isRunning}
          className="inline-flex items-center gap-1.5 rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-1.5 text-xs font-medium text-rose-300 transition hover:bg-rose-500/20 disabled:opacity-50"
        >
          <Trash2 className="h-3.5 w-3.5" />
          <span>从游戏库移除</span>
        </button>
      </div>

      {notice && (
        <div className="flex items-center gap-2 rounded-xl border border-emerald-500/40 bg-emerald-500/10 px-4 py-2.5 text-sm text-emerald-200">
          <CheckCircle2 className="h-4 w-4 shrink-0" />
          <span>{notice}</span>
        </div>
      )}

      {error && (
        <div className="rounded-xl border border-rose-500/40 bg-rose-500/10 p-3 text-sm text-rose-200">
          {error}
        </div>
      )}

      {/* Main Hero Card */}
      <section className="rounded-2xl border border-slate-800 bg-slate-900/70 p-6">
        <div className="flex flex-wrap items-start justify-between gap-5">
          <div className="flex min-w-0 flex-1 items-start gap-4">
            <div className="flex flex-col items-center gap-2">
              {coverSrc ? (
                <img
                  src={coverSrc}
                  alt={g.title}
                  className="h-24 w-24 rounded-xl border border-slate-700 bg-slate-950 object-cover"
                />
              ) : (
                <div className="flex h-24 w-24 items-center justify-center rounded-xl border border-slate-800 bg-slate-950 text-slate-600">
                  <Gamepad2 className="h-10 w-10" />
                </div>
              )}
              <div className="flex gap-1.5">
                <button
                  type="button"
                  onClick={handlePickCustomCover}
                  className="inline-flex items-center gap-1 rounded border border-slate-700 bg-slate-800 px-2 py-0.5 text-[11px] text-slate-200 hover:bg-slate-700"
                >
                  <ImageIcon className="h-3 w-3" />
                  <span>更换封面</span>
                </button>
                <button
                  type="button"
                  onClick={handleExtractCover}
                  className="rounded border border-slate-700 bg-slate-800 px-2 py-0.5 text-[11px] text-slate-300 hover:bg-slate-700"
                >
                  提取图标
                </button>
              </div>
            </div>

            <div className="min-w-0 flex-1">
              <h1 className="text-2xl font-semibold text-slate-100">{g.title}</h1>
              <p className="mt-1 truncate font-mono text-xs text-slate-500">{g.root_dir}</p>
              <div className="mt-3 flex flex-wrap gap-2 text-xs">
                <span className="rounded-md bg-slate-800 px-2.5 py-1 text-slate-200">
                  {g.engine_label}
                </span>
                <span className="rounded-md bg-slate-800 px-2.5 py-1 text-slate-300">
                  {localeLabel(g.detected_locale)}
                </span>
                <span className="rounded-md bg-slate-800 px-2.5 py-1 text-slate-400">
                  架构：{g.pe_arch}
                </span>
                <span className="rounded-md bg-slate-800 px-2.5 py-1 text-slate-400">
                  游玩时长：{formatPlayTime(g.play_time_seconds)}
                </span>
              </div>

              {/* Runner mode selector */}
              <div className="mt-4 flex flex-wrap items-center gap-2.5">
                <label className="text-xs font-medium text-slate-400">运行引擎</label>
                <select
                  value={g.runner_mode}
                  onChange={(e) => handleRunnerModeChange(e.target.value, false)}
                  disabled={isRunning}
                  className="rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-xs text-slate-100 focus:border-butter-500 focus:outline-none disabled:opacity-50"
                >
                  <option value="proton">GE-Proton（兼容性最佳）</option>
                  {detail.available_native_runner && (
                    <option value={detail.available_native_runner}>
                      {runnerModeLabel(detail.available_native_runner)}（Linux 原生直跑）
                      {detail.has_bundled_renpy_sh && detail.available_native_runner === "native_renpy"
                        ? " - 已检测到自带脚本"
                        : ""}
                    </option>
                  )}
                </select>
                {currentPrefix && g.runner_mode === "proton" && (
                  <span className="rounded-md bg-slate-800/80 px-2 py-1 text-[11px] text-slate-400">
                    沙盒：{currentPrefix.is_shared ? "共享" : "独立"}（{currentPrefix.name}）
                  </span>
                )}
              </div>

              {/* Custom tags */}
              <div className="mt-3 flex flex-wrap items-center gap-1.5">
                <Tag className="h-3.5 w-3.5 text-slate-500" />
                {g.tags.map((t) => (
                  <span
                    key={t}
                    className="inline-flex items-center gap-1 rounded-full bg-violet-500/15 px-2.5 py-0.5 text-xs text-violet-200"
                  >
                    <span>{t}</span>
                    <button
                      type="button"
                      onClick={() => handleRemoveTag(t)}
                      className="text-violet-300 hover:text-white"
                      aria-label={`移除标签 ${t}`}
                    >
                      <X className="h-3 w-3" />
                    </button>
                  </span>
                ))}
                <div className="inline-flex items-center gap-1">
                  <input
                    type="text"
                    value={newTag}
                    onChange={(e) => setNewTag(e.target.value)}
                    onKeyDown={(e) => e.key === "Enter" && handleAddTag()}
                    placeholder="添加标签…"
                    className="w-24 rounded-md border border-slate-700 bg-slate-950 px-2 py-0.5 text-xs text-slate-100 placeholder-slate-500 focus:border-butter-500 focus:outline-none"
                  />
                  <button
                    type="button"
                    onClick={handleAddTag}
                    className="rounded-md border border-slate-700 bg-slate-800 px-2 py-0.5 text-xs text-slate-200 hover:bg-slate-700"
                  >
                    添加标签
                  </button>
                </div>
              </div>
            </div>
          </div>

          <div className="flex flex-col gap-2 sm:flex-row">
            <button
              type="button"
              onClick={() => openPath(g.root_dir).catch(() => {})}
              className="inline-flex items-center justify-center gap-1.5 rounded-lg border border-slate-700 bg-slate-800 px-4 py-2.5 text-sm font-medium text-slate-200 transition hover:bg-slate-700"
            >
              <FolderOpen className="h-4 w-4" />
              <span>打开游戏目录</span>
            </button>

            {isRunning ? (
              <button
                type="button"
                onClick={() => onStopGame(g.id)}
                className="inline-flex items-center justify-center gap-2 rounded-lg bg-rose-600 px-5 py-2.5 text-sm font-medium text-white transition hover:bg-rose-500"
              >
                <Square className="h-4 w-4" />
                <span>停止运行</span>
              </button>
            ) : (
              <button
                type="button"
                onClick={primaryLaunchClick}
                className="inline-flex items-center justify-center gap-2 rounded-lg bg-butter-500 px-6 py-2.5 text-sm font-semibold text-slate-950 transition hover:bg-butter-400"
              >
                <Play className="h-4 w-4" />
                <span>
                  {g.has_embedded_mtool && g.prefer_mtool_launch && g.runner_mode === "proton"
                    ? "带内置 MTool 启动"
                    : "启动游戏"}
                </span>
              </button>
            )}
          </div>
        </div>

        {/* Recipe tips */}
        {detail.recipe_tips && (
          <div className="mt-4 rounded-xl border border-slate-800 bg-slate-950/60 p-3.5 text-xs leading-relaxed text-slate-300">
            <span className="font-medium text-butter-300">引擎提示：</span>
            {detail.recipe_tips}
          </div>
        )}

        {/* Crash diagnostic banner */}
        {lastStatus && lastStatus.game_id === g.id && lastStatus.diagnosis && (
          <div className="mt-4 flex items-start justify-between gap-3 rounded-xl border border-rose-500/40 bg-rose-500/10 p-3.5 text-sm text-rose-200">
            <div className="flex items-start gap-2">
              <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
              <span>{lastStatus.diagnosis}</span>
            </div>
            {lastStatus.log_path && (
              <button
                type="button"
                onClick={() => handleOpenLogFile(lastStatus.log_path!)}
                className="shrink-0 rounded-lg border border-rose-400/40 bg-rose-500/20 px-3 py-1 text-xs font-medium text-rose-100 hover:bg-rose-500/30"
              >
                查看日志
              </button>
            )}
          </div>
        )}
      </section>

      {/* MTool & Localization Panel (Forms A / B / C) */}
      <section className="space-y-4 rounded-2xl border border-slate-800 bg-slate-900/60 p-6">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-2">
            <Languages className="h-5 w-5 text-butter-400" />
            <h2 className="text-base font-semibold text-slate-100">MTool 与汉化管理</h2>
          </div>
          <button
            type="button"
            onClick={() => handleCopyWinePath(detail.game_wine_path)}
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-medium text-slate-200 hover:bg-slate-700"
          >
            <Copy className="h-3.5 w-3.5" />
            <span>复制游戏 Wine 路径</span>
          </button>
        </div>

        {/* Form A: Embedded MTool (always shown first) */}
        <div
          className={
            g.has_embedded_mtool
              ? "space-y-3 rounded-xl border border-amber-500/30 bg-amber-500/10 p-4"
              : "space-y-3 rounded-xl border border-slate-800 bg-slate-950/60 p-4"
          }
        >
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="min-w-0 space-y-1">
              <div
                className={
                  g.has_embedded_mtool
                    ? "flex flex-wrap items-center gap-2 text-sm font-medium text-amber-200"
                    : "text-xs font-medium text-slate-300"
                }
              >
                <span>
                  {g.has_embedded_mtool
                    ? "游戏目录内置 MTool（推荐）"
                    : "游戏目录内置 MTool（推荐，当前未自动检测到）"}
                </span>
                {g.has_embedded_mtool && detail.embedded_mtool_arch && (
                  <span className="rounded bg-amber-500/20 px-1.5 py-0.5 text-xs">
                    {detail.embedded_mtool_arch}
                  </span>
                )}
              </div>
              {g.has_embedded_mtool ? (
                <p className="truncate font-mono text-xs text-amber-200/80">
                  {g.embedded_mtool_exe ?? "已检测到 MTool 目录"}
                </p>
              ) : (
                <p className="text-xs text-slate-500">
                  未在游戏目录中自动检测到 MTool（很多汉化整合包自带的 MTool 可能改了文件名）。你可以手动指定游戏文件夹里的 MTool 程序。
                </p>
              )}
            </div>

            <div className="flex flex-wrap items-center gap-2">
              {g.has_embedded_mtool ? (
                <>
                  <button
                    type="button"
                    disabled={isRunning}
                    onClick={() => handleLaunchWithCompanion(true)}
                    className="inline-flex items-center gap-1.5 rounded-lg bg-amber-500 px-4 py-2 text-xs font-semibold text-slate-950 hover:bg-amber-400 disabled:opacity-50"
                  >
                    <Play className="h-3.5 w-3.5" />
                    <span>带内置 MTool 启动</span>
                  </button>
                  <button
                    type="button"
                    disabled={isRunning}
                    onClick={handlePickEmbeddedMtool}
                    className="rounded-lg border border-amber-400/30 bg-amber-500/10 px-3 py-2 text-xs font-medium text-amber-100 hover:bg-amber-500/20 disabled:opacity-50"
                  >
                    更换内置 MTool
                  </button>
                  <button
                    type="button"
                    disabled={isRunning}
                    onClick={handleClearEmbeddedMtool}
                    className="rounded-lg border border-slate-700 bg-slate-800 px-3 py-2 text-xs font-medium text-slate-300 hover:bg-slate-700 disabled:opacity-50"
                  >
                    清除指定
                  </button>
                </>
              ) : (
                <button
                  type="button"
                  disabled={isRunning}
                  onClick={handlePickEmbeddedMtool}
                  className="inline-flex items-center gap-1.5 rounded-lg border border-slate-700 bg-slate-800 px-3.5 py-1.5 text-xs font-medium text-slate-200 hover:bg-slate-700 disabled:opacity-50"
                >
                  <FolderOpen className="h-3.5 w-3.5" />
                  <span>手动指定目录内 MTool</span>
                </button>
              )}
            </div>
          </div>

          {g.has_embedded_mtool && (
            <>
              <label className="inline-flex cursor-pointer items-center gap-2 text-xs text-amber-100">
                <input
                  type="checkbox"
                  checked={g.prefer_mtool_launch}
                  onChange={(e) => handleTogglePreferMtool(e.target.checked)}
                  className="h-4 w-4 rounded"
                />
                <span>默认点击“启动游戏”时自动带内置 MTool 同沙盒伴随启动</span>
              </label>
              {archMismatchEmbedded && (
                <div className="flex items-start gap-2 rounded-lg border border-rose-500/40 bg-rose-500/15 p-2.5 text-xs text-rose-200">
                  <ShieldAlert className="mt-0.5 h-4 w-4 shrink-0" />
                  <span>
                    架构提醒：游戏主程序为 {g.pe_arch}，内置 MTool 为 {detail.embedded_mtool_arch}，若注入失败请查看运行日志。
                  </span>
                </div>
              )}
            </>
          )}
        </div>

        {/* Form B: External companion tool (optional) */}
        <div className="rounded-xl border border-slate-800 bg-slate-950/60 p-4">
          <div className="text-xs font-medium text-slate-300">
            外置公用伴随汉化工具（可选，仅当游戏目录内无内置 MTool 时使用）
          </div>
          {detail.mtool_profiles.length === 0 ? (
            <p className="mt-1.5 text-xs text-slate-500">
              未配置外置工具。大多数汉化整合包自带内置 MTool，直接使用上方区块即可；若游玩生肉或需要共用外部 MTool / LunaTranslator，可前往“设置 → 外部汉化工具”添加。
            </p>
          ) : (
            <div className="mt-2.5 flex flex-wrap items-center gap-2.5">
              <select
                value={selectedProfileId}
                onChange={(e) => setSelectedProfileId(e.target.value)}
                className="min-w-[220px] rounded-lg border border-slate-700 bg-slate-900 px-3 py-1.5 text-xs text-slate-100 focus:border-butter-500 focus:outline-none"
              >
                {detail.mtool_profiles.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name} ({p.tool_kind} · {p.pe_arch})
                  </option>
                ))}
              </select>
              <button
                type="button"
                disabled={isRunning || !selectedProfileId}
                onClick={() => handleLaunchWithCompanion(false)}
                className="inline-flex items-center gap-1.5 rounded-lg border border-butter-500/40 bg-butter-500/15 px-3.5 py-1.5 text-xs font-medium text-butter-200 hover:bg-butter-500/25 disabled:opacity-50"
              >
                <Play className="h-3.5 w-3.5" />
                <span>启动并伴随汉化工具</span>
              </button>
              {archMismatchExternal && (
                <span className="text-xs text-amber-300">
                  提醒：工具与游戏架构不一致（游戏 {g.pe_arch} / 工具 {selectedProfile.pe_arch}）
                </span>
              )}
            </div>
          )}

          {/* Unity BepInEx helper */}
          {g.engine_id === "unity" && (
            <div className="mt-3 flex flex-wrap items-center justify-between gap-2 border-t border-slate-800 pt-3 text-xs">
              <div className="text-slate-300">
                Unity 插件状态：
                {detail.unity_bepinex.has_bepinex ? (
                  <span className="ml-1 text-emerald-300">
                    已检测到 BepInEx
                    {detail.unity_bepinex.has_xunity_autotranslator
                      ? "（含 XUnity.AutoTranslator）"
                      : ""}
                  </span>
                ) : (
                  <span className="ml-1 text-slate-500">未检测到 BepInEx 目录</span>
                )}
              </div>
              {detail.unity_bepinex.plugins_dir && (
                <button
                  type="button"
                  onClick={() => openPath(detail.unity_bepinex.plugins_dir!).catch(() => {})}
                  className="rounded-md border border-slate-700 bg-slate-800 px-2.5 py-1 text-xs text-slate-200 hover:bg-slate-700"
                >
                  打开插件目录
                </button>
              )}
            </div>
          )}
        </div>

        {/* Form C: Offline Translation Files */}
        <div className="space-y-3 rounded-xl border border-slate-800 bg-slate-950/60 p-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="text-xs font-medium text-slate-300">
              离线翻译文件（TrsData.bin / ManualTransFile.json）
            </div>
            {hasLocFiles && (
              <button
                type="button"
                onClick={handleBackupTranslation}
                className="inline-flex items-center gap-1 rounded-md border border-slate-700 bg-slate-800 px-3 py-1 text-xs font-medium text-slate-200 hover:bg-slate-700"
              >
                <ArchiveRestore className="h-3.5 w-3.5" />
                <span>备份翻译文件</span>
              </button>
            )}
          </div>

          {!hasLocFiles ? (
            <p className="text-xs text-slate-500">未检测到离线翻译文件。</p>
          ) : (
            <div className="space-y-2 text-xs text-slate-300">
              {detail.translation_files.trs_data_bin && (
                <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg bg-slate-900 px-3 py-2">
                  <span className="font-mono">{detail.translation_files.trs_data_bin.rel_path}</span>
                  <span className="text-slate-400">
                    {formatBytes(detail.translation_files.trs_data_bin.size_bytes)} · 更新于{" "}
                    {formatDateTime(detail.translation_files.trs_data_bin.modified_at)}
                  </span>
                </div>
              )}
              {detail.translation_files.manual_trans && (
                <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg bg-slate-900 px-3 py-2">
                  <span className="font-mono">{detail.translation_files.manual_trans.rel_path}</span>
                  <span className="text-slate-400">
                    {formatBytes(detail.translation_files.manual_trans.size_bytes)} · 更新于{" "}
                    {formatDateTime(detail.translation_files.manual_trans.modified_at)}
                  </span>
                </div>
              )}
              {detail.translation_files.manual_trans_stats && (
                <div className="rounded-lg bg-slate-900/80 px-3 py-2 text-slate-300">
                  ManualTransFile 条目统计：共{" "}
                  <strong className="text-slate-100">
                    {detail.translation_files.manual_trans_stats.total_entries}
                  </strong>{" "}
                  条，已翻译{" "}
                  <strong className="text-emerald-300">
                    {detail.translation_files.manual_trans_stats.translated_entries}
                  </strong>{" "}
                  条，未翻译{" "}
                  <strong className="text-amber-300">
                    {detail.translation_files.manual_trans_stats.untranslated_entries}
                  </strong>{" "}
                  条
                  {detail.translation_files.manual_trans_stats.has_meta_key && (
                    <span className="ml-2 text-slate-500">（已保护 MTool_Meta 元数据键）</span>
                  )}
                </div>
              )}
            </div>
          )}

          {detail.translation_backups.length > 0 && (
            <div className="space-y-1.5 border-t border-slate-800 pt-3">
              <div className="text-[11px] text-slate-400">历史翻译备份：</div>
              {detail.translation_backups.map((bk) => (
                <div
                  key={bk.backup_id}
                  className="flex flex-wrap items-center justify-between gap-2 rounded-lg bg-slate-900/60 px-3 py-1.5 text-xs"
                >
                  <div className="text-slate-300">
                    <span className="font-mono text-slate-200">{bk.backup_id}</span>
                    <span className="ml-2 text-slate-500">
                      {formatDateTime(bk.created_at)} · {formatBytes(bk.total_bytes)}
                    </span>
                  </div>
                  <button
                    type="button"
                    onClick={() => handleRestoreTranslation(bk.backup_id)}
                    className="rounded border border-slate-700 bg-slate-800 px-2.5 py-0.5 text-[11px] text-slate-200 hover:bg-slate-700"
                  >
                    恢复翻译文件
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>
      </section>

      {/* AI Translator & Glossary Panel */}
      <GameTranslatorPanel
        gameId={g.id}
        hasManualTrans={Boolean(detail.translation_files.manual_trans)}
        onRefreshDetail={refresh}
      />

      {/* Save & Translation Memory Backup/Restore Panel (Phase 4) */}
      <GameBackupPanel gameId={g.id} />

      {/* Collapsible Advanced Settings */}
      <section className="rounded-2xl border border-slate-800 bg-slate-900/60">
        <button
          type="button"
          onClick={() => setAdvancedOpen((v) => !v)}
          className="flex w-full items-center justify-between px-6 py-4 text-left"
        >
          <div className="flex items-center gap-2">
            {advancedOpen ? (
              <ChevronDown className="h-4 w-4 text-slate-400" />
            ) : (
              <ChevronRight className="h-4 w-4 text-slate-400" />
            )}
            <span className="text-base font-semibold text-slate-100">高级设置</span>
            <span className="text-xs text-slate-500">
              主程序 / 区域 / 独立沙盒 / winetricks / 环境变量
            </span>
          </div>
        </button>

        {advancedOpen && (
          <div className="space-y-5 border-t border-slate-800 px-6 py-5">
            <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
              <div>
                <label className="mb-1.5 block text-xs font-medium text-slate-300">显示标题</label>
                <input
                  type="text"
                  value={title}
                  onChange={(e) => setTitle(e.target.value)}
                  className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-100 focus:border-butter-500 focus:outline-none"
                />
              </div>

              <div>
                <label className="mb-1.5 block text-xs font-medium text-slate-300">
                  主程序可执行文件
                </label>
                <select
                  value={exePath}
                  onChange={(e) => setExePath(e.target.value)}
                  className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-100 focus:border-butter-500 focus:outline-none"
                >
                  {detail.exe_candidates.map((c) => (
                    <option key={c.path} value={c.path}>
                      {c.rel_path} ({c.arch}, {formatBytes(c.size_bytes)})
                    </option>
                  ))}
                  {!detail.exe_candidates.some((c) => c.path === exePath) && (
                    <option value={exePath}>{exePath}</option>
                  )}
                </select>
              </div>

              <div>
                <label className="mb-1.5 block text-xs font-medium text-slate-300">
                  运行区域（Locale）
                </label>
                <select
                  value={locale}
                  onChange={(e) => setLocale(e.target.value)}
                  className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-100 focus:border-butter-500 focus:outline-none"
                >
                  <option value="ja_JP.UTF-8">日区 (ja_JP.UTF-8)</option>
                  <option value="zh_CN.UTF-8">中区 (zh_CN.UTF-8)</option>
                  <option value="en_US.UTF-8">英文 (en_US.UTF-8)</option>
                </select>
              </div>

              <div>
                <label className="mb-1.5 block text-xs font-medium text-slate-300">
                  沙盒前缀（WINEPREFIX）
                </label>
                <div className="flex gap-2">
                  <select
                    value={prefixId}
                    onChange={(e) => setPrefixId(e.target.value)}
                    className="flex-1 rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-100 focus:border-butter-500 focus:outline-none"
                  >
                    {detail.prefixes.map((p) => (
                      <option key={p.id} value={p.id}>
                        {p.name}
                      </option>
                    ))}
                  </select>
                  {currentPrefix?.is_shared !== false && (
                    <button
                      type="button"
                      onClick={handleSwitchDedicatedPrefix}
                      className="inline-flex shrink-0 items-center gap-1 rounded-lg border border-slate-700 bg-slate-800 px-3 py-2 text-xs font-medium text-slate-200 hover:bg-slate-700"
                    >
                      <Box className="h-3.5 w-3.5" />
                      <span>切换到独立沙盒</span>
                    </button>
                  )}
                </div>
              </div>
            </div>

            {/* Winetricks quick actions */}
            <div className="space-y-2 rounded-xl border border-slate-800 bg-slate-950/60 p-4">
              <div className="flex items-center gap-1.5 text-xs font-medium text-slate-200">
                <Wrench className="h-3.5 w-3.5 text-butter-400" />
                <span>按需依赖补装（winetricks）</span>
              </div>
              <div className="flex flex-wrap gap-2">
                {COMMON_WINETRICKS.map((item) => {
                  const installed = currentPrefix?.winetricks.includes(item.verb) ?? false;
                  const busy = wtBusy === item.verb;
                  return (
                    <button
                      key={item.verb}
                      type="button"
                      disabled={Boolean(wtBusy) || isRunning}
                      onClick={() => handleRunWinetricks(item.verb)}
                      className={`inline-flex items-center gap-1.5 rounded-lg border px-3 py-1.5 text-xs font-medium transition disabled:opacity-50 ${
                        installed
                          ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-300"
                          : "border-slate-700 bg-slate-800 text-slate-200 hover:bg-slate-700"
                      }`}
                    >
                      {busy && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
                      <span>
                        {item.label}（{item.verb}）{installed ? " ✓" : ""}
                      </span>
                    </button>
                  );
                })}
              </div>
            </div>

            <div>
              <label className="mb-1.5 block text-xs font-medium text-slate-300">
                启动参数（空格分隔）
              </label>
              <input
                type="text"
                value={launchArgsText}
                onChange={(e) => setLaunchArgsText(e.target.value)}
                placeholder="例如 --disable-gpu -windowed"
                className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 font-mono text-sm text-slate-100 placeholder-slate-500 focus:border-butter-500 focus:outline-none"
              />
            </div>

            {Object.keys(detail.recipe_env).length > 0 && (
              <div className="rounded-lg border border-slate-800 bg-slate-950/60 p-3 text-xs">
                <div className="mb-1 font-medium text-slate-300">引擎配方默认注入环境变量：</div>
                <div className="flex flex-wrap gap-2 font-mono text-slate-400">
                  {Object.entries(detail.recipe_env).map(([k, v]) => (
                    <span key={k} className="rounded bg-slate-900 px-2 py-0.5">
                      {k}={v}
                    </span>
                  ))}
                </div>
              </div>
            )}

            <div className="space-y-2">
              <div className="flex items-center justify-between">
                <label className="text-xs font-medium text-slate-300">
                  自定义环境变量覆盖（优先级最高）
                </label>
                <button
                  type="button"
                  onClick={() => setEnvRows((r) => [...r, { key: "", value: "" }])}
                  className="inline-flex items-center gap-1 rounded-md border border-slate-700 bg-slate-800 px-2.5 py-1 text-xs text-slate-200 hover:bg-slate-700"
                >
                  <Plus className="h-3.5 w-3.5" />
                  <span>添加变量</span>
                </button>
              </div>
              {envRows.length === 0 ? (
                <p className="text-xs text-slate-500">暂无自定义环境变量。</p>
              ) : (
                <div className="space-y-2">
                  {envRows.map((row, idx) => (
                    <div key={idx} className="flex items-center gap-2">
                      <input
                        type="text"
                        value={row.key}
                        onChange={(e) =>
                          setEnvRows((prev) =>
                            prev.map((item, i) =>
                              i === idx ? { ...item, key: e.target.value } : item
                            )
                          )
                        }
                        placeholder="变量名"
                        className="w-1/3 rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 font-mono text-xs text-slate-100 focus:border-butter-500 focus:outline-none"
                      />
                      <input
                        type="text"
                        value={row.value}
                        onChange={(e) =>
                          setEnvRows((prev) =>
                            prev.map((item, i) =>
                              i === idx ? { ...item, value: e.target.value } : item
                            )
                          )
                        }
                        placeholder="变量值"
                        className="flex-1 rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 font-mono text-xs text-slate-100 focus:border-butter-500 focus:outline-none"
                      />
                      <button
                        type="button"
                        onClick={() => setEnvRows((prev) => prev.filter((_, i) => i !== idx))}
                        className="rounded-lg border border-rose-500/30 bg-rose-500/10 px-2.5 py-1.5 text-xs text-rose-300 hover:bg-rose-500/20"
                      >
                        删除
                      </button>
                    </div>
                  ))}
                </div>
              )}
            </div>

            <div className="flex items-center gap-3 pt-1">
              <button
                type="button"
                onClick={handleSaveAdvanced}
                className="inline-flex items-center gap-2 rounded-lg bg-butter-500 px-5 py-2 text-sm font-medium text-slate-950 transition hover:bg-butter-400"
              >
                <Save className="h-4 w-4" />
                <span>保存配置</span>
              </button>
            </div>
          </div>
        )}
      </section>

      {/* Logs Section */}
      <section className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-2">
            <FileText className="h-5 w-5 text-slate-400" />
            <h2 className="text-base font-semibold text-slate-100">运行日志与排查</h2>
          </div>
          {detail.log_files.length > 0 && (
            <div className="flex items-center gap-2">
              <select
                value={selectedLogPath ?? ""}
                onChange={(e) => handleOpenLogFile(e.target.value)}
                className="rounded-lg border border-slate-700 bg-slate-950 px-3 py-1.5 text-xs text-slate-100 focus:border-butter-500 focus:outline-none"
              >
                {detail.log_files.map((p) => (
                  <option key={p} value={p}>
                    {p.split("/").pop()}
                  </option>
                ))}
              </select>
              <button
                type="button"
                onClick={() =>
                  selectedLogPath
                    ? handleOpenLogFile(selectedLogPath)
                    : setShowLogViewer((v) => !v)
                }
                className="rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-medium text-slate-200 hover:bg-slate-700"
              >
                查看日志
              </button>
            </div>
          )}
        </div>

        {(isRunning || liveLogs.length > 0 || wtBusy) && (
          <div className="mt-4 max-h-60 overflow-auto rounded-xl border border-slate-800 bg-slate-950 p-3 font-mono text-xs leading-relaxed text-slate-300">
            {liveLogs.length === 0 ? (
              <div className="text-slate-500">正在等待进程输出…</div>
            ) : (
              liveLogs.map((l, i) => (
                <div key={i} className={l.is_stderr ? "text-amber-300" : "text-slate-300"}>
                  {l.line}
                </div>
              ))
            )}
          </div>
        )}

        {showLogViewer && fileLogContent && (
          <pre className="mt-4 max-h-72 overflow-auto rounded-xl border border-slate-800 bg-slate-950 p-3 font-mono text-xs leading-relaxed text-slate-300">
            {fileLogContent}
          </pre>
        )}

        {!isRunning && !wtBusy && liveLogs.length === 0 && detail.log_files.length === 0 && (
          <p className="mt-2 text-xs text-slate-500">
            尚无启动日志，点击“启动游戏”后将自动记录最近 5 份日志。
          </p>
        )}
      </section>

      {/* Localization Protection Confirmation Modal */}
      {runnerConfirm && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm">
          <div className="w-full max-w-md rounded-2xl border border-amber-500/40 bg-slate-900 p-6 shadow-2xl">
            <div className="flex items-start gap-3">
              <ShieldAlert className="mt-0.5 h-6 w-6 shrink-0 text-amber-400" />
              <div>
                <h2 className="text-lg font-semibold text-slate-100">汉化保护提醒</h2>
                <p className="mt-2 text-sm leading-relaxed text-slate-300">
                  {runnerConfirm.warning}
                </p>
              </div>
            </div>
            <div className="mt-6 flex items-center justify-end gap-3">
              <button
                type="button"
                onClick={() => setRunnerConfirm(null)}
                className="rounded-lg border border-slate-700 bg-slate-800 px-4 py-2 text-sm font-medium text-slate-200 hover:bg-slate-700"
              >
                保持 GE-Proton
              </button>
              <button
                type="button"
                onClick={() => handleRunnerModeChange(runnerConfirm.targetMode, true)}
                className="rounded-lg bg-amber-500 px-4 py-2 text-sm font-medium text-slate-950 hover:bg-amber-400"
              >
                确认切换为原生直跑
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
