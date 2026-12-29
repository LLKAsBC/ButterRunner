import { useState, useEffect, useCallback } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  Library,
  FolderPlus,
  DownloadCloud,
  Settings,
  Loader2,
} from "lucide-react";
import {
  api,
  parseIpcError,
  SerializedError,
  AppSettings,
  GameLogEvent,
  GameStatusEvent,
  GameSummary,
  LaunchOptions,
  RuntimeProgressEvent,
  formatBytes,
} from "./lib/api";
import { LibraryPage } from "./pages/LibraryPage";
import { ImportPage } from "./pages/ImportPage";
import { RuntimesPage } from "./pages/RuntimesPage";
import { SettingsPage } from "./pages/SettingsPage";
import { GameDetailPage } from "./pages/GameDetailPage";
import { ErrorBanner } from "./components/ErrorBanner";

type NavKey = "library" | "import" | "runtimes" | "settings";

export default function App() {
  const [activeNav, setActiveNav] = useState<NavKey>("library");
  const [selectedGameId, setSelectedGameId] = useState<string | null>(null);
  const [games, setGames] = useState<GameSummary[]>([]);
  const [runningIds, setRunningIds] = useState<Set<string>>(new Set());
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [progressMap, setProgressMap] = useState<Record<string, RuntimeProgressEvent>>({});
  const [liveLogsMap, setLiveLogsMap] = useState<Record<string, GameLogEvent[]>>({});
  const [lastStatusMap, setLastStatusMap] = useState<Record<string, GameStatusEvent>>({});
  const [toastError, setToastError] = useState<SerializedError | null>(null);

  // Missing runtimes one-click modal
  const [missingModal, setMissingModal] = useState<{
    message: string;
    missing: string[];
    pendingGameId: string;
  } | null>(null);
  const [installingMissing, setInstallingMissing] = useState(false);

  const refreshGames = useCallback(async () => {
    try {
      const [list, running] = await Promise.all([api.listGames(), api.getRunningGames()]);
      setGames(list);
      setRunningIds(new Set(running));
    } catch (e) {
      setToastError(parseIpcError(e));
    }
  }, []);

  useEffect(() => {
    refreshGames();
    api.getSettings().then(setSettings).catch(() => {});

    const unlistenPromises = [
      listen<RuntimeProgressEvent>("runtime://progress", (event) => {
        setProgressMap((prev) => ({
          ...prev,
          [event.payload.runtime_id]: event.payload,
        }));
      }),
      listen<GameStatusEvent>("game://status", (event) => {
        const st = event.payload;
        setLastStatusMap((prev) => ({ ...prev, [st.game_id]: st }));
        setRunningIds((prev) => {
          const next = new Set(prev);
          if (st.status === "running") {
            next.add(st.game_id);
          } else {
            next.delete(st.game_id);
          }
          return next;
        });
        if (st.status !== "running") {
          refreshGames();
        }
      }),
      listen<GameLogEvent>("game://log", (event) => {
        const entry = event.payload;
        setLiveLogsMap((prev) => {
          const existing = prev[entry.game_id] ?? [];
          const next = [...existing, entry];
          if (next.length > 300) next.splice(0, next.length - 300);
          return { ...prev, [entry.game_id]: next };
        });
      }),
    ];

    return () => {
      for (const p of unlistenPromises) {
        p.then((fn) => fn());
      }
    };
  }, [refreshGames]);

  async function handleLaunchGame(gameId: string, options?: LaunchOptions) {
    setToastError(null);
    setLiveLogsMap((prev) => ({ ...prev, [gameId]: [] }));
    try {
      await api.launchGame(gameId, options);
      setRunningIds((prev) => new Set(prev).add(gameId));
    } catch (e) {
      const parsed = parseIpcError(e);
      if (parsed.code === "missing_runtimes" && parsed.missing_runtimes?.length) {
        setMissingModal({
          message: parsed.message,
          missing: parsed.missing_runtimes,
          pendingGameId: gameId,
        });
      } else {
        setToastError(parsed);
      }
    }
  }

  async function handleStopGame(gameId: string) {
    setToastError(null);
    try {
      await api.stopGame(gameId);
    } catch (e) {
      setToastError(parseIpcError(e));
    }
  }

  async function handleInstallMissingAndLaunch() {
    if (!missingModal) return;
    setInstallingMissing(true);
    setToastError(null);
    try {
      const remote = await api.listAvailableRuntimes();
      for (const kind of missingModal.missing) {
        const target = remote.find((r) => r.kind === kind && !r.installed);
        if (target) {
          await api.installRuntime(target.id);
        }
      }
      const pending = missingModal.pendingGameId;
      setMissingModal(null);
      await handleLaunchGame(pending);
    } catch (e) {
      setToastError(parseIpcError(e));
    } finally {
      setInstallingMissing(false);
    }
  }

  const navItems: Array<{ key: NavKey; label: string; icon: typeof Library }> = [
    { key: "library", label: "游戏库", icon: Library },
    { key: "import", label: "导入与扫描", icon: FolderPlus },
    { key: "runtimes", label: "运行时管家", icon: DownloadCloud },
    { key: "settings", label: "设置", icon: Settings },
  ];

  return (
    <div className="flex h-screen overflow-hidden bg-slate-950 text-slate-100">
      {/* Sidebar */}
      <aside className="flex w-56 shrink-0 flex-col border-r border-slate-800 bg-slate-950/90 p-4">
        <div className="flex items-center gap-2.5 px-2 pb-6 pt-1">
          <div className="flex h-8 w-8 items-center justify-center rounded-lg bg-butter-500 text-sm font-bold text-slate-950">
            BR
          </div>
          <div>
            <div className="text-sm font-semibold tracking-wide text-slate-100">ButterRunner</div>
            <div className="text-[11px] text-slate-500">Linux 游戏启动器</div>
          </div>
        </div>

        <nav className="flex-1 space-y-1">
          {navItems.map((item) => {
            const Icon = item.icon;
            const active = activeNav === item.key && !selectedGameId;
            return (
              <button
                key={item.key}
                type="button"
                onClick={() => {
                  setSelectedGameId(null);
                  setActiveNav(item.key);
                }}
                className={`flex w-full items-center gap-2.5 rounded-lg px-3 py-2 text-sm font-medium transition ${
                  active
                    ? "bg-butter-500/15 text-butter-300"
                    : "text-slate-400 hover:bg-slate-900 hover:text-slate-100"
                }`}
              >
                <Icon className="h-4 w-4 shrink-0" />
                <span>{item.label}</span>
              </button>
            );
          })}
        </nav>

        <div className="border-t border-slate-800/80 px-2 pt-3 text-[11px] text-slate-500">
          <div>v0.1.0 · AGPL-3.0</div>
          <div className="mt-0.5">
            {runningIds.size > 0 ? `正在运行 ${runningIds.size} 款游戏` : "当前无运行中游戏"}
          </div>
        </div>
      </aside>

      {/* Main content */}
      <main className="flex-1 overflow-y-auto px-8 py-7">
        {toastError && (
          <div className="mb-5">
            <ErrorBanner error={toastError} onDismiss={() => setToastError(null)} />
          </div>
        )}

        <div className="mx-auto max-w-5xl">
          {selectedGameId ? (
            <GameDetailPage
              gameId={selectedGameId}
              isRunning={runningIds.has(selectedGameId)}
              liveLogs={liveLogsMap[selectedGameId] ?? []}
              lastStatus={lastStatusMap[selectedGameId] ?? null}
              onBack={() => {
                setSelectedGameId(null);
                refreshGames();
              }}
              onLaunchGame={handleLaunchGame}
              onStopGame={handleStopGame}
              onDeleted={() => {
                setSelectedGameId(null);
                refreshGames();
              }}
            />
          ) : activeNav === "library" ? (
            <LibraryPage
              games={games}
              runningIds={runningIds}
              onSelectGame={(id) => setSelectedGameId(id)}
              onLaunchGame={handleLaunchGame}
              onStopGame={handleStopGame}
              onGoImport={() => setActiveNav("import")}
            />
          ) : activeNav === "import" ? (
            <ImportPage
              defaultExtractDir={settings?.default_extract_dir ?? ""}
              onScanComplete={refreshGames}
              onSelectGame={(id) => setSelectedGameId(id)}
            />
          ) : activeNav === "runtimes" ? (
            <RuntimesPage progressMap={progressMap} onRuntimesChanged={refreshGames} />
          ) : (
            <SettingsPage onSettingsSaved={(s) => setSettings(s)} />
          )}
        </div>
      </main>

      {/* Missing runtimes one-click download dialog */}
      {missingModal && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm">
          <div className="w-full max-w-md rounded-2xl border border-slate-700 bg-slate-900 p-6 shadow-2xl">
            <h2 className="text-lg font-semibold text-slate-100">缺少必要运行组件</h2>
            <p className="mt-2 text-sm leading-relaxed text-slate-300">{missingModal.message}</p>
            <p className="mt-2 text-xs text-slate-400">
              点击“一键下载并启动”后，将自动从官方 GitHub Release 下载并校验：
              {missingModal.missing
                .map((m) =>
                  m === "umu"
                    ? "umu-launcher"
                    : m === "proton"
                    ? "GE-Proton"
                    : "Noto Sans CJK 字体"
                )
                .join("、")}
              。
            </p>

            {installingMissing && (() => {
              const activeProg = Object.values(progressMap).find(
                (p) =>
                  p.phase === "downloading" ||
                  p.phase === "verifying" ||
                  p.phase === "extracting"
              );
              const pct =
                activeProg && activeProg.total_bytes > 0
                  ? Math.min(
                      100,
                      Math.round((activeProg.downloaded_bytes / activeProg.total_bytes) * 100)
                    )
                  : 0;
              return (
                <div className="mt-4 space-y-2 rounded-lg border border-slate-800 bg-slate-950 p-3 text-xs text-butter-300">
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex min-w-0 items-center gap-2">
                      <Loader2 className="h-4 w-4 shrink-0 animate-spin" />
                      <span className="truncate">
                        {activeProg?.message ?? "正在拉取并安装组件，可前往“运行时管家”查看详细进度…"}
                      </span>
                    </div>
                    {activeProg && (
                      <span className="shrink-0 text-slate-400">
                        {activeProg.phase === "downloading"
                          ? `${pct}% · ${formatBytes(activeProg.speed_bytes_per_sec)}/s`
                          : activeProg.phase === "verifying"
                          ? "校验中"
                          : "解压中"}
                      </span>
                    )}
                  </div>
                  {activeProg && (
                    <div className="h-1.5 w-full overflow-hidden rounded-full bg-slate-800">
                      <div
                        className="h-full rounded-full bg-butter-500 transition-all"
                        style={{
                          width: `${activeProg.phase === "downloading" ? pct : 100}%`,
                        }}
                      />
                    </div>
                  )}
                </div>
              );
            })()}

            <div className="mt-6 flex items-center justify-end gap-3">
              <button
                type="button"
                onClick={() => {
                  setMissingModal(null);
                  setSelectedGameId(null);
                  setActiveNav("runtimes");
                }}
                className="rounded-lg border border-slate-700 bg-slate-800 px-4 py-2 text-sm font-medium text-slate-200 hover:bg-slate-700"
              >
                前往运行时管家
              </button>
              <button
                type="button"
                onClick={() => setMissingModal(null)}
                className="rounded-lg border border-slate-700 bg-slate-900 px-4 py-2 text-sm font-medium text-slate-300 hover:bg-slate-800"
              >
                {installingMissing ? "后台继续并关闭" : "取消"}
              </button>
              <button
                type="button"
                onClick={handleInstallMissingAndLaunch}
                disabled={installingMissing}
                className="inline-flex items-center gap-2 rounded-lg bg-butter-500 px-4 py-2 text-sm font-medium text-slate-950 hover:bg-butter-400 disabled:opacity-50"
              >
                {installingMissing && <Loader2 className="h-4 w-4 animate-spin" />}
                <span>{installingMissing ? "正在下载…" : "一键下载并启动"}</span>
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
