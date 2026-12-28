import { useState, useMemo } from "react";
import { Play, Square, Search, FolderPlus, ChevronRight, Languages, Clock, Cpu } from "lucide-react";
import { GameSummary, formatPlayTime, localeLabel } from "../lib/api";

interface LibraryPageProps {
  games: GameSummary[];
  runningIds: Set<string>;
  onSelectGame: (gameId: string) => void;
  onLaunchGame: (gameId: string) => void;
  onStopGame: (gameId: string) => void;
  onGoImport: () => void;
}

export function LibraryPage({
  games,
  runningIds,
  onSelectGame,
  onLaunchGame,
  onStopGame,
  onGoImport,
}: LibraryPageProps) {
  const [search, setSearch] = useState("");
  const [engineFilter, setEngineFilter] = useState("all");
  const [locFilter, setLocFilter] = useState<"all" | "localized" | "raw">("all");

  const engines = useMemo(() => {
    const map = new Map<string, string>();
    for (const g of games) {
      map.set(g.engine_id, g.engine_label);
    }
    return Array.from(map.entries());
  }, [games]);

  const filtered = useMemo(() => {
    const kw = search.trim().toLowerCase();
    return games.filter((g) => {
      if (kw) {
        const hay = `${g.title} ${g.engine_label} ${g.root_dir}`.toLowerCase();
        if (!hay.includes(kw)) return false;
      }
      if (engineFilter !== "all" && g.engine_id !== engineFilter) return false;
      const hasLoc = g.has_embedded_mtool || g.has_trs_data_bin || g.has_manual_trans;
      if (locFilter === "localized" && !hasLoc) return false;
      if (locFilter === "raw" && hasLoc) return false;
      return true;
    });
  }, [games, search, engineFilter, locFilter]);

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-semibold text-slate-100">游戏库</h1>
          <p className="mt-1 text-sm text-slate-400">
            已收录 {games.length} 款游戏
            {filtered.length !== games.length ? `（当前筛选显示 ${filtered.length} 款）` : ""}
          </p>
        </div>
        <button
          type="button"
          onClick={onGoImport}
          className="inline-flex items-center gap-2 rounded-lg bg-butter-500 px-4 py-2 text-sm font-medium text-slate-950 transition hover:bg-butter-400"
        >
          <FolderPlus className="h-4 w-4" />
          <span>导入与扫描</span>
        </button>
      </div>

      {/* Filters */}
      <div className="grid grid-cols-1 gap-3 md:grid-cols-12">
        <div className="relative md:col-span-6">
          <Search className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-slate-400" />
          <input
            type="text"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder="搜索游戏标题、引擎或路径…"
            className="w-full rounded-lg border border-slate-700 bg-slate-900 py-2 pl-9 pr-3 text-sm text-slate-100 placeholder-slate-500 focus:border-butter-500 focus:outline-none"
          />
        </div>
        <div className="md:col-span-3">
          <select
            value={engineFilter}
            onChange={(e) => setEngineFilter(e.target.value)}
            className="w-full rounded-lg border border-slate-700 bg-slate-900 px-3 py-2 text-sm text-slate-100 focus:border-butter-500 focus:outline-none"
          >
            <option value="all">全部引擎</option>
            {engines.map(([id, label]) => (
              <option key={id} value={id}>
                {label}
              </option>
            ))}
          </select>
        </div>
        <div className="md:col-span-3">
          <select
            value={locFilter}
            onChange={(e) => setLocFilter(e.target.value as "all" | "localized" | "raw")}
            className="w-full rounded-lg border border-slate-700 bg-slate-900 px-3 py-2 text-sm text-slate-100 focus:border-butter-500 focus:outline-none"
          >
            <option value="all">全部汉化状态</option>
            <option value="localized">检测到汉化组件</option>
            <option value="raw">未检测到外置汉化</option>
          </select>
        </div>
      </div>

      {/* Game list */}
      {games.length === 0 ? (
        <div className="flex flex-col items-center justify-center rounded-2xl border border-dashed border-slate-700 bg-slate-900/40 px-6 py-16 text-center">
          <div className="rounded-2xl bg-slate-800 p-4 text-butter-400">
            <FolderPlus className="h-8 w-8" />
          </div>
          <h2 className="mt-4 text-lg font-medium text-slate-100">还没有收录任何游戏</h2>
          <p className="mt-2 max-w-md text-sm text-slate-400">
            点击下方按钮导入压缩包（自动防乱码解压）或扫描已有游戏目录，ButterRunner 会自动识别引擎并配置共享沙盒。
          </p>
          <button
            type="button"
            onClick={onGoImport}
            className="mt-6 inline-flex items-center gap-2 rounded-lg bg-butter-500 px-5 py-2.5 text-sm font-medium text-slate-950 transition hover:bg-butter-400"
          >
            <FolderPlus className="h-4 w-4" />
            <span>扫描目录或导入压缩包</span>
          </button>
        </div>
      ) : filtered.length === 0 ? (
        <div className="rounded-xl border border-slate-800 bg-slate-900/50 p-10 text-center text-sm text-slate-400">
          没有符合筛选条件的游戏。
        </div>
      ) : (
        <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
          {filtered.map((game) => {
            const isRunning = runningIds.has(game.id);
            const hasLoc =
              game.has_embedded_mtool || game.has_trs_data_bin || game.has_manual_trans;

            return (
              <div
                key={game.id}
                className="group flex flex-col justify-between rounded-xl border border-slate-800 bg-slate-900/70 p-4 transition hover:border-slate-600"
              >
                <div className="flex items-start justify-between gap-3">
                  <button
                    type="button"
                    onClick={() => onSelectGame(game.id)}
                    className="min-w-0 flex-1 text-left"
                  >
                    <div className="flex items-center gap-2">
                      <h3 className="truncate text-base font-semibold text-slate-100 group-hover:text-butter-300">
                        {game.title}
                      </h3>
                      {isRunning && (
                        <span className="shrink-0 rounded-full bg-emerald-500/20 px-2 py-0.5 text-xs font-medium text-emerald-300">
                          运行中
                        </span>
                      )}
                    </div>
                    <p className="mt-1 truncate text-xs text-slate-500">{game.root_dir}</p>

                    <div className="mt-3 flex flex-wrap gap-2 text-xs">
                      <span className="inline-flex items-center gap-1 rounded-md bg-slate-800 px-2 py-1 text-slate-300">
                        <Cpu className="h-3 w-3 text-slate-400" />
                        {game.engine_label}
                      </span>
                      <span className="rounded-md bg-slate-800 px-2 py-1 text-slate-300">
                        {localeLabel(game.detected_locale)}
                      </span>
                      {game.pe_arch !== "unknown" && (
                        <span className="rounded-md bg-slate-800 px-2 py-1 text-slate-400">
                          {game.pe_arch}
                        </span>
                      )}
                      {hasLoc && (
                        <span className="inline-flex items-center gap-1 rounded-md bg-amber-500/15 px-2 py-1 text-amber-300">
                          <Languages className="h-3 w-3" />
                          {game.has_embedded_mtool ? "检测到内置 MTool" : "检测到汉化文件"}
                        </span>
                      )}
                    </div>
                  </button>
                </div>

                <div className="mt-4 flex items-center justify-between border-t border-slate-800/80 pt-3">
                  <span className="inline-flex items-center gap-1.5 text-xs text-slate-400">
                    <Clock className="h-3.5 w-3.5" />
                    {formatPlayTime(game.play_time_seconds)}
                  </span>
                  <div className="flex items-center gap-2">
                    <button
                      type="button"
                      onClick={() => onSelectGame(game.id)}
                      className="inline-flex items-center gap-1 rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-medium text-slate-200 transition hover:bg-slate-700"
                    >
                      <span>查看详情</span>
                      <ChevronRight className="h-3.5 w-3.5" />
                    </button>
                    {isRunning ? (
                      <button
                        type="button"
                        onClick={() => onStopGame(game.id)}
                        className="inline-flex items-center gap-1.5 rounded-lg bg-rose-600 px-3.5 py-1.5 text-xs font-medium text-white transition hover:bg-rose-500"
                      >
                        <Square className="h-3.5 w-3.5" />
                        <span>停止运行</span>
                      </button>
                    ) : (
                      <button
                        type="button"
                        onClick={() => onLaunchGame(game.id)}
                        className="inline-flex items-center gap-1.5 rounded-lg bg-butter-500 px-3.5 py-1.5 text-xs font-medium text-slate-950 transition hover:bg-butter-400"
                      >
                        <Play className="h-3.5 w-3.5" />
                        <span>启动游戏</span>
                      </button>
                    )}
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
