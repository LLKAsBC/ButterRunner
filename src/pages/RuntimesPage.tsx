import { useState, useEffect } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  Download,
  Trash2,
  CheckCircle2,
  RefreshCw,
  Loader2,
  ShieldCheck,
  Info,
  FolderOpen,
  ExternalLink,
} from "lucide-react";
import {
  api,
  parseIpcError,
  RemoteRuntimeInfo,
  InstalledRuntime,
  RuntimeProgressEvent,
  formatBytes,
  runtimeKindLabel,
} from "../lib/api";

interface RuntimesPageProps {
  progressMap: Record<string, RuntimeProgressEvent>;
  onRuntimesChanged: () => void;
}

const KIND_ORDER = [
  "umu",
  "proton",
  "font",
  "nwjs",
  "easyrpg",
  "mkxp_z",
  "renpy",
  "llama_server",
  "llm_model",
  "onnxruntime",
  "mt_model",
  "ocr_model",
];

export function RuntimesPage({ progressMap, onRuntimesChanged }: RuntimesPageProps) {
  const [installed, setInstalled] = useState<InstalledRuntime[]>([]);
  const [remote, setRemote] = useState<RemoteRuntimeInfo[]>([]);
  const [loadingRemote, setLoadingRemote] = useState(false);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  // Local runtime import form
  const [localKind, setLocalKind] = useState("mkxp_z");
  const [localName, setLocalName] = useState("");
  const [localVersion, setLocalVersion] = useState("");
  const [localPath, setLocalPath] = useState("");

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

  async function handlePickLocalPath(isDir: boolean) {
    const selected = await open({ directory: isDir, multiple: false });
    if (typeof selected === "string" && selected) {
      setLocalPath(selected);
    }
  }

  async function handleImportLocal() {
    if (!localPath.trim()) {
      setError("请先选择本地运行时文件或目录。");
      return;
    }
    setError(null);
    try {
      await api.registerLocalRuntime(localKind, localName, localVersion, localPath);
      setLocalName("");
      setLocalVersion("");
      setLocalPath("");
      await refreshInstalled();
      await refreshRemote();
      onRuntimesChanged();
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-semibold text-slate-100">运行时管家</h1>
          <p className="mt-1 text-sm text-slate-400">
            涵盖阶段 1 通用兼容层（umu / GE-Proton / 开源字库）与阶段 2 轻量原生直跑引擎（NW.js / EasyRPG / mkxp-z / Ren'Py）。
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
            尚未安装任何组件。请在下方点击“下载组件”获取 umu-launcher、GE-Proton 与开源字体；原生直跑引擎可按需下载。
          </p>
        ) : (
          <div className="mt-3 space-y-2.5">
            {installed.map((rt) => (
              <div
                key={rt.id}
                className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-slate-800 bg-slate-950/60 p-3.5"
              >
                <div className="min-w-0">
                  <div className="flex flex-wrap items-center gap-2">
                    <CheckCircle2 className="h-4 w-4 shrink-0 text-emerald-400" />
                    <span className="font-medium text-slate-100">{rt.name}</span>
                    <span className="rounded bg-slate-800 px-1.5 py-0.5 text-[11px] text-slate-400">
                      {rt.kind}
                    </span>
                    {rt.is_default && (
                      <span className="rounded-full bg-butter-500/20 px-2 py-0.5 text-xs text-butter-300">
                        默认使用
                      </span>
                    )}
                    {rt.size_bytes > 0 && (
                      <span className="text-xs text-slate-500">{formatBytes(rt.size_bytes)}</span>
                    )}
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
      {KIND_ORDER.map((kind) => {
        const items = remote.filter((r) => r.kind === kind);
        return (
          <section
            key={kind}
            className="rounded-2xl border border-slate-800 bg-slate-900/60 p-5"
          >
            <h2 className="text-base font-semibold text-slate-100">
              {runtimeKindLabel(kind)}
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
                            {item.size_bytes > 0 && (
                              <span className="rounded bg-slate-800 px-2 py-0.5 text-xs text-slate-400">
                                {formatBytes(item.size_bytes)}
                              </span>
                            )}
                            {item.manual_only ? (
                              <span className="rounded bg-amber-500/15 px-2 py-0.5 text-xs text-amber-300">
                                需手动下载后导入
                              </span>
                            ) : item.upstream_verified ? (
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
                        ) : item.manual_only && item.manual_guide_url ? (
                          <button
                            type="button"
                            onClick={() => openUrl(item.manual_guide_url!).catch(() => {})}
                            className="inline-flex items-center gap-1.5 rounded-lg border border-amber-500/40 bg-amber-500/10 px-4 py-2 text-xs font-medium text-amber-200 transition hover:bg-amber-500/20"
                          >
                            <ExternalLink className="h-3.5 w-3.5" />
                            <span>前往下载页</span>
                          </button>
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
                                : "安装中"}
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

      {/* Import Local Runtime */}
      <section className="space-y-4 rounded-2xl border border-slate-800 bg-slate-900/60 p-5">
        <div>
          <h2 className="text-base font-semibold text-slate-100">导入本地运行时</h2>
          <p className="mt-1 text-xs text-slate-400">
            适用于从 GitHub Actions 手动下载的 mkxp-z，或其他你已自行解压在本地的开源引擎（卸载时仅解除登记，不会删除你的原始目录）。
          </p>
        </div>

        <div className="grid grid-cols-1 gap-3 md:grid-cols-3">
          <select
            value={localKind}
            onChange={(e) => setLocalKind(e.target.value)}
            className="rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-100 focus:border-butter-500 focus:outline-none"
          >
            <option value="mkxp_z">mkxp-z</option>
            <option value="nwjs">NW.js</option>
            <option value="easyrpg">EasyRPG Player</option>
            <option value="renpy">Ren'Py SDK</option>
            <option value="llama_server">llama-server</option>
            <option value="llm_model">本地 GGUF 模型</option>
            <option value="onnxruntime">ONNX Runtime</option>
            <option value="mt_model">离线 ONNX 翻译模型</option>
            <option value="ocr_model">本地 OCR 模型包</option>
            <option value="proton">GE-Proton</option>
            <option value="umu">umu-launcher</option>
          </select>
          <input
            type="text"
            value={localName}
            onChange={(e) => setLocalName(e.target.value)}
            placeholder="显示名称（可选）"
            className="rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-100 placeholder-slate-500 focus:border-butter-500 focus:outline-none"
          />
          <input
            type="text"
            value={localVersion}
            onChange={(e) => setLocalVersion(e.target.value)}
            placeholder="版本号（可选）"
            className="rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-100 placeholder-slate-500 focus:border-butter-500 focus:outline-none"
          />
        </div>

        <div className="flex flex-wrap gap-3">
          <input
            type="text"
            value={localPath}
            onChange={(e) => setLocalPath(e.target.value)}
            placeholder="选择可执行文件或解压目录路径…"
            className="min-w-[240px] flex-1 rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-100 placeholder-slate-500 focus:border-butter-500 focus:outline-none"
          />
          <button
            type="button"
            onClick={() => handlePickLocalPath(false)}
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-700 bg-slate-800 px-3.5 py-2 text-xs font-medium text-slate-200 hover:bg-slate-700"
          >
            <FolderOpen className="h-4 w-4" />
            <span>选择文件</span>
          </button>
          <button
            type="button"
            onClick={() => handlePickLocalPath(true)}
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-700 bg-slate-800 px-3.5 py-2 text-xs font-medium text-slate-200 hover:bg-slate-700"
          >
            <FolderOpen className="h-4 w-4" />
            <span>选择目录</span>
          </button>
          <button
            type="button"
            onClick={handleImportLocal}
            className="rounded-lg bg-butter-500 px-4 py-2 text-xs font-medium text-slate-950 hover:bg-butter-400"
          >
            导入本地运行时
          </button>
        </div>
      </section>
    </div>
  );
}
