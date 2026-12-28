import { useState, useEffect } from "react";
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
} from "lucide-react";
import {
  api,
  parseIpcError,
  GameDetail,
  GameLogEvent,
  GameStatusEvent,
  formatBytes,
  formatPlayTime,
  localeLabel,
} from "../lib/api";

interface GameDetailPageProps {
  gameId: string;
  isRunning: boolean;
  liveLogs: GameLogEvent[];
  lastStatus: GameStatusEvent | null;
  onBack: () => void;
  onLaunchGame: (gameId: string) => void;
  onStopGame: (gameId: string) => void;
  onDeleted: () => void;
}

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
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [savedNotice, setSavedNotice] = useState(false);

  // Editable advanced fields
  const [title, setTitle] = useState("");
  const [exePath, setExePath] = useState("");
  const [locale, setLocale] = useState("ja_JP.UTF-8");
  const [prefixId, setPrefixId] = useState("shared-ja");
  const [launchArgsText, setLaunchArgsText] = useState("");
  const [envRows, setEnvRows] = useState<Array<{ key: string; value: string }>>([]);

  // Log viewer
  const [showLogViewer, setShowLogViewer] = useState(false);
  const [selectedLogPath, setSelectedLogPath] = useState<string | null>(null);
  const [fileLogContent, setFileLogContent] = useState<string>("");

  async function refresh() {
    try {
      const d = await api.getGameDetail(gameId);
      setDetail(d);
      setTitle(d.game.title);
      setExePath(d.game.exe_path);
      setLocale(d.game.detected_locale);
      setPrefixId(d.game.prefix_id ?? "shared-ja");
      setLaunchArgsText(d.game.launch_args.join(" "));
      setEnvRows(
        Object.entries(d.game.env_overrides).map(([key, value]) => ({ key, value }))
      );
      if (d.log_files.length > 0 && !selectedLogPath) {
        setSelectedLogPath(d.log_files[0]);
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
    setSavedNotice(false);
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
      setSavedNotice(true);
      setTimeout(() => setSavedNotice(false), 2500);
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
  const hasLoc = g.has_embedded_mtool || g.has_trs_data_bin || g.has_manual_trans;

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

      {/* Main Hero Card */}
      <section className="rounded-2xl border border-slate-800 bg-slate-900/70 p-6">
        <div className="flex flex-wrap items-start justify-between gap-4">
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
          </div>

          <div className="flex items-center gap-2.5">
            <button
              type="button"
              onClick={() => openPath(g.root_dir).catch(() => {})}
              className="inline-flex items-center gap-1.5 rounded-lg border border-slate-700 bg-slate-800 px-4 py-2.5 text-sm font-medium text-slate-200 transition hover:bg-slate-700"
            >
              <FolderOpen className="h-4 w-4" />
              <span>打开游戏目录</span>
            </button>

            {isRunning ? (
              <button
                type="button"
                onClick={() => onStopGame(g.id)}
                className="inline-flex items-center gap-2 rounded-lg bg-rose-600 px-5 py-2.5 text-sm font-medium text-white transition hover:bg-rose-500"
              >
                <Square className="h-4 w-4" />
                <span>停止运行</span>
              </button>
            ) : (
              <button
                type="button"
                onClick={() => onLaunchGame(g.id)}
                className="inline-flex items-center gap-2 rounded-lg bg-butter-500 px-6 py-2.5 text-sm font-semibold text-slate-950 transition hover:bg-butter-400"
              >
                <Play className="h-4 w-4" />
                <span>启动游戏</span>
              </button>
            )}
          </div>
        </div>

        {/* Localization / MTool markers */}
        {hasLoc && (
          <div className="mt-4 flex items-start gap-2.5 rounded-xl border border-amber-500/30 bg-amber-500/10 p-3.5 text-xs text-amber-200">
            <Languages className="mt-0.5 h-4 w-4 shrink-0" />
            <div className="space-y-1">
              <div className="font-medium">检测到汉化组件（阶段 2 将支持自动伴随启动）</div>
              <div className="flex flex-wrap gap-2 text-amber-200/90">
                {g.has_embedded_mtool && (
                  <span>
                    内置 MTool：{g.embedded_mtool_exe ?? "已检测到目录"}
                  </span>
                )}
                {g.has_trs_data_bin && <span>包含 TrsData.bin</span>}
                {g.has_manual_trans && <span>包含 ManualTransFile.json</span>}
              </div>
            </div>
          </div>
        )}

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

      {error && (
        <div className="rounded-xl border border-rose-500/40 bg-rose-500/10 p-3 text-sm text-rose-200">
          {error}
        </div>
      )}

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
            <span className="text-xs text-slate-500">主程序切换 / 区域 / 沙盒 / 环境变量</span>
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
                  共享沙盒（WINEPREFIX）
                </label>
                <select
                  value={prefixId}
                  onChange={(e) => setPrefixId(e.target.value)}
                  className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-100 focus:border-butter-500 focus:outline-none"
                >
                  {detail.prefixes.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.name}
                    </option>
                  ))}
                </select>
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

            {/* Recipe default env display */}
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

            {/* User env overrides */}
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
              {savedNotice && (
                <span className="inline-flex items-center gap-1.5 text-sm text-emerald-300">
                  <CheckCircle2 className="h-4 w-4" />
                  已保存
                </span>
              )}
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

        {(isRunning || liveLogs.length > 0) && (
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

        {!isRunning && liveLogs.length === 0 && detail.log_files.length === 0 && (
          <p className="mt-2 text-xs text-slate-500">尚无启动日志，点击“启动游戏”后将自动记录最近 5 份日志。</p>
        )}
      </section>
    </div>
  );
}
