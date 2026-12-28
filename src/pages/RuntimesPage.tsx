import { useState, useEffect } from "react";
import { Download, Trash2, CheckCircle2, RefreshCw, Loader2, ShieldCheck, Info } from "lucide-react";
import {
  api,
  parseIpcError,
  RemoteRuntimeInfo,
  InstalledRuntime,
  RuntimeProgressEvent,
  formatBytes,
} from "../lib/api";

interface RuntimesPageProps {
  progressMap: Record<string, RuntimeProgressEvent>;
  onRuntimesChanged: () => void;
}

const KIND_LABELS: Record<string, string> = {
  umu: "启动调度器（umu-launcher）",
  proton: "兼容层（GE-Proton）",
  font: "开源中日文字体（Noto Sans CJK）",
};

export function RuntimesPage({ progressMap, onRuntimesChanged }: RuntimesPageProps) {
  const [installed, setInstalled] = useState<InstalledRuntime[]>([]);
  const [remote, setRemote] = useState<RemoteRuntimeInfo[]>([]);
  const [loadingRemote, setLoadingRemote] = useState(false);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  async function refreshInstalled() {
    try {
      const list = await api.listInstalledRuntimes();
      setInstalled(list);
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function refreshRemote() {
    setLoadingRemote(true);
    setError(null);
    try {
      const list = await api.listAvailableRuntimes();
      setRemote(list);
    } catch (e) {
      setError(parseIpcError(e).message);
    } finally {
      setLoadingRemote(false);
    }
  }

  useEffect(() => {
    refreshInstalled();
    refreshRemote();
  }, []);

  async function handleInstall(id: string) {
    setBusyId(id);
    setError(null);
    try {
      await api.installRuntime(id);
      await refreshInstalled();
      await refreshRemote();
      onRuntimesChanged();
    } catch (e) {
      setError(parseIpcError(e).message);
    } finally {
      setBusyId(null);
    }
  }

  async function handleSetDefault(id: string) {
    setError(null);
    try {
      await api.setDefaultRuntime(id);
      await refreshInstalled();
      await refreshRemote();
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function handleUninstall(id: string) {
    setError(null);
    try {
      await api.uninstallRuntime(id);
      await refreshInstalled();
      await refreshRemote();
      onRuntimesChanged();
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  const kinds = ["umu", "proton", "font"];

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-semibold text-slate-100">运行时管家</h1>
          <p className="mt-1 text-sm text-slate-400">
            所有开源组件均从官方 GitHub Release 按需下载，并作为独立外部进程隔离调用。
          </p>
        </div>
        <button
          type="button"
          onClick={refreshRemote}
          disabled={loadingRemote}
          className="inline-flex items-center gap-2 rounded-lg border border-slate-700 bg-slate-800 px-4 py-2 text-sm font-medium text-slate-100 transition hover:bg-slate-700 disabled:opacity-50"
        >
          <RefreshCw className={`h-4 w-4 ${loadingRemote ? "animate-spin" : ""}`} />
          <span>刷新组件列表</span>
        </button>
      </div>

      {error && (
        <div className="rounded-xl border border-rose-500/40 bg-rose-500/10 p-4 text-sm text-rose-200">
          {error}
        </div>
      )}

      {/* Installed Summary */}
      <section className="rounded-2xl border border-slate-800 bg-slate-900/60 p-5">
        <h2 className="text-base font-semibold text-slate-100">已安装组件</h2>
        {installed.length === 0 ? (
          <p className="mt-2 text-sm text-slate-400">
            尚未安装任何组件。请在下方点击“下载组件”获取 umu-launcher、GE-Proton 与开源字体。
          </p>
        ) : (
          <div className="mt-3 space-y-2.5">
            {installed.map((rt) => (
              <div
                key={rt.id}
                className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-slate-800 bg-slate-950/60 p-3.5"
              >
                <div className="min-w-0">
                  <div className="flex items-center gap-2">
                    <CheckCircle2 className="h-4 w-4 shrink-0 text-emerald-400" />
                    <span className="font-medium text-slate-100">{rt.name}</span>
                    {rt.is_default && (
                      <span className="rounded-full bg-butter-500/20 px-2 py-0.5 text-xs text-butter-300">
                        默认使用
                      </span>
                    )}
                    <span className="text-xs text-slate-500">{formatBytes(rt.size_bytes)}</span>
                  </div>
                  <p className="mt-1 truncate font-mono text-xs text-slate-500">{rt.install_path}</p>
                </div>
                <div className="flex items-center gap-2">
                  {!rt.is_default && (
                    <button
                      type="button"
                      onClick={() => handleSetDefault(rt.id)}
                      className="rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-medium text-slate-200 transition hover:bg-slate-700"
                    >
                      设为默认
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => handleUninstall(rt.id)}
                    className="inline-flex items-center gap-1 rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-1.5 text-xs font-medium text-rose-300 transition hover:bg-rose-500/20"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                    <span>卸载组件</span>
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}
      </section>

      {/* Remote catalog grouped by kind */}
      {kinds.map((kind) => {
        const items = remote.filter((r) => r.kind === kind);
        return (
          <section
            key={kind}
            className="rounded-2xl border border-slate-800 bg-slate-900/60 p-5"
          >
            <h2 className="text-base font-semibold text-slate-100">
              {KIND_LABELS[kind] ?? kind}
            </h2>
            {loadingRemote && items.length === 0 ? (
              <div className="mt-3 flex items-center gap-2 text-sm text-slate-400">
                <Loader2 className="h-4 w-4 animate-spin" />
                <span>正在获取最新版本信息…</span>
              </div>
            ) : items.length === 0 ? (
              <p className="mt-2 text-sm text-slate-500">
                暂未获取到该分类的远程版本（如网络受限，请在“设置”中配置代理后刷新）。
              </p>
            ) : (
              <div className="mt-3 space-y-3">
                {items.map((item) => {
                  const prog = progressMap[item.id];
                  const isActive =
                    busyId === item.id ||
                    (prog &&
                      (prog.phase === "downloading" ||
                        prog.phase === "verifying" ||
                        prog.phase === "extracting"));
                  const pct =
                    prog && prog.total_bytes > 0
                      ? Math.min(100, Math.round((prog.downloaded_bytes / prog.total_bytes) * 100))
                      : 0;

                  return (
                    <div
                      key={item.id}
                      className="rounded-xl border border-slate-800 bg-slate-950/60 p-4"
                    >
                      <div className="flex flex-wrap items-start justify-between gap-3">
                        <div className="min-w-0 flex-1">
                          <div className="flex flex-wrap items-center gap-2">
                            <span className="font-medium text-slate-100">{item.name}</span>
                            <span className="rounded bg-slate-800 px-2 py-0.5 text-xs text-slate-400">
                              {formatBytes(item.size_bytes)}
                            </span>
                            {item.upstream_verified ? (
                              <span className="inline-flex items-center gap-1 rounded bg-emerald-500/15 px-2 py-0.5 text-xs text-emerald-300">
                                <ShieldCheck className="h-3 w-3" />
                                官方摘要校验
                              </span>
                            ) : (
                              <span className="inline-flex items-center gap-1 rounded bg-slate-800 px-2 py-0.5 text-xs text-slate-400">
                                <Info className="h-3 w-3" />
                                仅本地计算哈希
                              </span>
                            )}
                          </div>
                          <p className="mt-1 text-xs text-slate-400">{item.description}</p>
                          <p className="mt-1 font-mono text-[11px] text-slate-500">
                            {item.asset_name}
                          </p>
                        </div>

                        {item.installed ? (
                          <span className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-500/15 px-3 py-1.5 text-xs font-medium text-emerald-300">
                            <CheckCircle2 className="h-3.5 w-3.5" />
                            已安装
                          </span>
                        ) : (
                          <button
                            type="button"
                            onClick={() => handleInstall(item.id)}
                            disabled={Boolean(isActive)}
                            className="inline-flex items-center gap-1.5 rounded-lg bg-butter-500 px-4 py-2 text-xs font-medium text-slate-950 transition hover:bg-butter-400 disabled:opacity-50"
                          >
                            {isActive ? (
                              <Loader2 className="h-3.5 w-3.5 animate-spin" />
                            ) : (
                              <Download className="h-3.5 w-3.5" />
                            )}
                            <span>{isActive ? "正在安装…" : "下载组件"}</span>
                          </button>
                        )}
                      </div>

                      {prog && isActive && (
                        <div className="mt-3 space-y-1.5">
                          <div className="flex items-center justify-between text-xs text-slate-400">
                            <span>{prog.message}</span>
                            <span>
                              {prog.phase === "downloading"
                                ? `${pct}% · ${formatBytes(prog.speed_bytes_per_sec)}/s`
                                : prog.phase === "verifying"
                                ? "校验中"
                                : "解压中"}
                            </span>
                          </div>
                          <div className="h-1.5 w-full overflow-hidden rounded-full bg-slate-800">
                            <div
                              className="h-full rounded-full bg-butter-500 transition-all"
                              style={{ width: `${prog.phase === "downloading" ? pct : 100}%` }}
                            />
                          </div>
                        </div>
                      )}
                    </div>
                  );
                })}
              </div>
            )}
          </section>
        );
      })}
    </div>
  );
}
