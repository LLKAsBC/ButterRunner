import { useState, useEffect, useMemo } from "react";
import {
  Play,
  Square,
  Search,
  FolderPlus,
  ChevronRight,
  Languages,
  Clock,
  Cpu,
  Gamepad2,
} from "lucide-react";
import { api, GameSummary, formatPlayTime, localeLabel, runnerModeLabel } from "../lib/api";

interface LibraryPageProps {
  games: GameSummary[];
  runningIds: Set<string>;
  onSelectGame: (gameId: string) => void;
  onLaunchGame: (gameId: string) => void;
  onStopGame: (gameId: string) => void;
  onGoImport: () => void;
}

function CoverThumb({ coverPath, title }: { coverPath: string | null; title: string }) {
  const [src, setSrc] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    if (!coverPath) {
      setSrc(null);
      return;
    }
    api
      .getCoverDataUrl(coverPath)
      .then((url) => {
        if (active) setSrc(url);
      })
      .catch(() => {
        if (active) setSrc(null);
      });
    return () => {
      active = false;
    };
  }, [coverPath]);

  if (src) {
    return (
      <img
        src={src}
        alt={title}
        className="h-16 w-16 shrink-0 rounded-xl border border-slate-700/80 bg-slate-950 object-cover"
      />
    );
  }
  return (
    <div className="flex h-16 w-16 shrink-0 items-center justify-center rounded-xl border border-slate-800 bg-slate-950 text-slate-600">
      <Gamepad2 className="h-7 w-7" />
    </div>
  );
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
  const [locFilter, setLocFilter] = useState("all");
  const [runnerFilter, setRunnerFilter] = useState("all");
  const [tagFilter, setTagFilter] = useState("all");

  const engines = useMemo(() => {
    const map = new Map<string, string>();
    for (const g of games) {
      map.set(g.engine_id, g.engine_label);
    }
    return Array.from(map.entries());
  }, [games]);

  const allTags = useMemo(() => {
    const set = new Set<string>();
    for (const g of games) {
      for (const t of g.tags) {
        if (t.trim()) set.add(t.trim());
      }
    }
    return Array.from(set).sort();
  }, [games]);

  const filtered = useMemo(() => {
    const kw = search.trim().toLowerCase();
    return games.filter((g) => {
      if (kw) {
        const hay = `${g.title} ${g.engine_label} ${g.root_dir} ${g.tags.join(" ")}`.toLowerCase();
        if (!hay.includes(kw)) return false;
      }
      if (engineFilter !== "all" && g.engine_id !== engineFilter) return false;
      if (runnerFilter === "proton" && g.runner_mode !== "proton") return false;
      if (runnerFilter === "native" && g.runner_mode === "proton") return false;
      if (locFilter === "embedded_mtool" && !g.has_embedded_mtool) return false;
      if (locFilter === "trs_data_bin" && !g.has_trs_data_bin) return false;
      if (locFilter === "manual_trans" && !g.has_manual_trans) return false;
      if (
        locFilter === "none" &&
        (g.has_embedded_mtool || g.has_trs_data_bin || g.has_manual_trans)
      ) {
        return false;
      }
      if (tagFilter !== "all" && !g.tags.includes(tagFilter)) return false;
      return true;
    });
  }, [games, search, engineFilter, locFilter, runnerFilter, tagFilter]);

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
        <div className="relative md:col-span-4">
          <Search className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-slate-400" />
          <input
            type="text"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder="搜索标题、引擎、标签或路径…"
            className="w-full rounded-lg border border-slate-700 bg-slate-900 py-2 pl-9 pr-3 text-sm text-slate-100 placeholder-slate-500 focus:border-butter-500 focus:outline-none"
          />
        </div>
        <div className="md:col-span-2">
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
        <div className="md:col-span-2">
          <select
            value={locFilter}
            onChange={(e) => setLocFilter(e.target.value)}
            className="w-full rounded-lg border border-slate-700 bg-slate-900 px-3 py-2 text-sm text-slate-100 focus:border-butter-500 focus:outline-none"
          >
            <option value="all">全部汉化状态</option>
            <option value="embedded_mtool">内置 MTool</option>
            <option value="trs_data_bin">含 TrsData.bin</option>
            <option value="manual_trans">含 ManualTransFile</option>
            <option value="none">未检测到汉化</option>
          </select>
        </div>
        <div className="md:col-span-2">
          <select
            value={runnerFilter}
            onChange={(e) => setRunnerFilter(e.target.value)}
            className="w-full rounded-lg border border-slate-700 bg-slate-900 px-3 py-2 text-sm text-slate-100 focus:border-butter-500 focus:outline-none"
          >
            <option value="all">全部运行方式</option>
            <option value="proton">GE-Proton</option>
            <option value="native">Linux 原生直跑</option>
          </select>
        </div>
        <div className="md:col-span-2">
          <select
            value={tagFilter}
            onChange={(e) => setTagFilter(e.target.value)}
            className="w-full rounded-lg border border-slate-700 bg-slate-900 px-3 py-2 text-sm text-slate-100 focus:border-butter-500 focus:outline-none"
          >
            <option value="all">全部标签</option>
            {allTags.map((t) => (
              <option key={t} value={t}>
                {t}
              </option>
            ))}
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
            点击下方按钮导入压缩包（自动防乱码解压）或扫描已有游戏目录，ButterRunner 会自动识别引擎、提取图标并配置共享沙盒。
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
                <div className="flex items-start gap-3.5">
                  <CoverThumb coverPath={game.cover_path} title={game.title} />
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
                    <p className="mt-0.5 truncate text-xs text-slate-500">{game.root_dir}</p>

                    <div className="mt-2.5 flex flex-wrap gap-1.5 text-xs">
                      <span className="inline-flex items-center gap-1 rounded-md bg-slate-800 px-2 py-0.5 text-slate-300">
                        <Cpu className="h-3 w-3 text-slate-400" />
                        {game.engine_label}
                      </span>
                      <span
                        className={`rounded-md px-2 py-0.5 ${
                          game.runner_mode === "proton"
                            ? "bg-slate-800 text-slate-300"
                            : "bg-sky-500/15 text-sky-300"
                        }`}
                      >
                        {runnerModeLabel(game.runner_mode)}
                      </span>
                      <span className="rounded-md bg-slate-800 px-2 py-0.5 text-slate-400">
                        {localeLabel(game.detected_locale)}
                      </span>
                      {hasLoc && (
                        <span className="inline-flex items-center gap-1 rounded-md bg-amber-500/15 px-2 py-0.5 text-amber-300">
                          <Languages className="h-3 w-3" />
                          {game.has_embedded_mtool ? "内置 MTool" : "离线汉化"}
                        </span>
                      )}
                      {game.tags.map((tag) => (
                        <span
                          key={tag}
                          className="rounded-md bg-violet-500/15 px-2 py-0.5 text-violet-300"
                        >
                          {tag}
                        </span>
                      ))}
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
