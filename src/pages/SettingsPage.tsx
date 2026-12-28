import { useState, useEffect } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { openPath } from "@tauri-apps/plugin-opener";
import { Save, FolderOpen, CheckCircle2, Globe } from "lucide-react";
import { api, parseIpcError, AppSettings, AppPaths, ProxyMode } from "../lib/api";

interface SettingsPageProps {
  onSettingsSaved: (s: AppSettings) => void;
}

export function SettingsPage({ onSettingsSaved }: SettingsPageProps) {
  const [proxyMode, setProxyMode] = useState<ProxyMode>("direct");
  const [proxyUrl, setProxyUrl] = useState("");
  const [defaultExtractDir, setDefaultExtractDir] = useState("");
  const [paths, setPaths] = useState<AppPaths | null>(null);
  const [savedNotice, setSavedNotice] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    Promise.all([api.getSettings(), api.getStoragePaths()])
      .then(([s, p]) => {
        setProxyMode(s.proxy_mode);
        setProxyUrl(s.proxy_url);
        setDefaultExtractDir(s.default_extract_dir);
        setPaths(p);
      })
      .catch((e) => setError(parseIpcError(e).message));
  }, []);

  async function handleSave() {
    setError(null);
    setSavedNotice(false);
    try {
      const updated = await api.updateSettings({
        proxy_mode: proxyMode,
        proxy_url: proxyUrl,
        default_extract_dir: defaultExtractDir,
      });
      onSettingsSaved(updated);
      setSavedNotice(true);
      setTimeout(() => setSavedNotice(false), 2500);
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function handlePickExtractDir() {
    const selected = await open({ directory: true, multiple: false });
    if (typeof selected === "string" && selected) {
      setDefaultExtractDir(selected);
    }
  }

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-semibold text-slate-100">设置</h1>
        <p className="mt-1 text-sm text-slate-400">
          配置组件下载网络代理、默认解压目录以及查看本地 XDG 数据存储位置。
        </p>
      </div>

      {error && (
        <div className="rounded-xl border border-rose-500/40 bg-rose-500/10 p-3 text-sm text-rose-200">
          {error}
        </div>
      )}

      {/* Network proxy */}
      <section className="space-y-4 rounded-2xl border border-slate-800 bg-slate-900/60 p-6">
        <div className="flex items-center gap-2">
          <Globe className="h-5 w-5 text-butter-400" />
          <h2 className="text-lg font-semibold text-slate-100">网络代理（用于下载组件与运行时）</h2>
        </div>

        <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
          <div>
            <label className="mb-1.5 block text-xs font-medium text-slate-300">代理模式</label>
            <select
              value={proxyMode}
              onChange={(e) => setProxyMode(e.target.value as ProxyMode)}
              className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-100 focus:border-butter-500 focus:outline-none"
            >
              <option value="direct">直连（不使用代理）</option>
              <option value="system">跟随系统环境变量</option>
              <option value="custom">自定义代理地址</option>
            </select>
          </div>
          <div>
            <label className="mb-1.5 block text-xs font-medium text-slate-300">
              自定义代理地址
            </label>
            <input
              type="text"
              value={proxyUrl}
              disabled={proxyMode !== "custom"}
              onChange={(e) => setProxyUrl(e.target.value)}
              placeholder="例如 http://127.0.0.1:7897"
              className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-100 placeholder-slate-500 focus:border-butter-500 focus:outline-none disabled:opacity-50"
            />
          </div>
        </div>

        <div className="pt-2">
          <label className="mb-1.5 block text-xs font-medium text-slate-300">
            默认压缩包解压目录
          </label>
          <div className="flex flex-wrap gap-3">
            <input
              type="text"
              value={defaultExtractDir}
              onChange={(e) => setDefaultExtractDir(e.target.value)}
              placeholder="例如 /home/mutsumi/Games"
              className="min-w-[240px] flex-1 rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-100 placeholder-slate-500 focus:border-butter-500 focus:outline-none"
            />
            <button
              type="button"
              onClick={handlePickExtractDir}
              className="inline-flex items-center gap-2 rounded-lg border border-slate-700 bg-slate-800 px-4 py-2 text-sm font-medium text-slate-100 transition hover:bg-slate-700"
            >
              <FolderOpen className="h-4 w-4" />
              <span>选择目录</span>
            </button>
          </div>
        </div>

        <div className="flex items-center gap-3 pt-2">
          <button
            type="button"
            onClick={handleSave}
            className="inline-flex items-center gap-2 rounded-lg bg-butter-500 px-5 py-2 text-sm font-medium text-slate-950 transition hover:bg-butter-400"
          >
            <Save className="h-4 w-4" />
            <span>保存设置</span>
          </button>
          {savedNotice && (
            <span className="inline-flex items-center gap-1.5 text-sm text-emerald-300">
              <CheckCircle2 className="h-4 w-4" />
              已保存
            </span>
          )}
        </div>
      </section>

      {/* XDG Storage Paths */}
      {paths && (
        <section className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6">
          <h2 className="text-lg font-semibold text-slate-100">本地数据目录（XDG 规范）</h2>
          <div className="mt-4 divide-y divide-slate-800 rounded-xl border border-slate-800 bg-slate-950/60">
            {[
              { label: "配置目录", path: paths.config_dir },
              { label: "数据库与数据目录", path: paths.data_dir },
              { label: "运行时目录", path: paths.runtimes_dir },
              { label: "开源字体目录", path: paths.fonts_dir },
              { label: "共享沙盒（Prefixes）", path: paths.prefixes_dir },
              { label: "启动日志目录", path: paths.logs_dir },
              { label: "缓存目录", path: paths.cache_dir },
            ].map((row) => (
              <div
                key={row.label}
                className="flex flex-wrap items-center justify-between gap-2 px-4 py-3 text-sm"
              >
                <div className="min-w-0">
                  <div className="font-medium text-slate-200">{row.label}</div>
                  <div className="truncate font-mono text-xs text-slate-500">{row.path}</div>
                </div>
                <button
                  type="button"
                  onClick={() => openPath(row.path).catch(() => {})}
                  className="rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-medium text-slate-200 transition hover:bg-slate-700"
                >
                  打开目录
                </button>
              </div>
            ))}
          </div>
        </section>
      )}
    </div>
  );
}
