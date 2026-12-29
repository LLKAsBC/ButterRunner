import { useState, useEffect } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { openPath } from "@tauri-apps/plugin-opener";
import { Save, FolderOpen, CheckCircle2, Globe, Languages, Trash2, Plus, KeyRound, Sparkles } from "lucide-react";
import { api, parseIpcError, AppSettings, AppPaths, ProxyMode, MtoolProfile } from "../lib/api";
import { PasswordBookPanel } from "../components/PasswordBookPanel";
import { TranslatorSettingsPanel } from "../components/TranslatorSettingsPanel";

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

  // External companion localization tools (MTool / LunaTranslator)
  const [profiles, setProfiles] = useState<MtoolProfile[]>([]);
  const [toolName, setToolName] = useState("");
  const [toolKind, setToolKind] = useState<"mtool" | "lunatranslator" | "custom">("mtool");
  const [toolExePath, setToolExePath] = useState("");
  const [toolArgsText, setToolArgsText] = useState("");

  async function refreshProfiles() {
    try {
      const list = await api.listMtoolProfiles();
      setProfiles(list);
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  useEffect(() => {
    Promise.all([api.getSettings(), api.getStoragePaths()])
      .then(([s, p]) => {
        setProxyMode(s.proxy_mode);
        setProxyUrl(s.proxy_url);
        setDefaultExtractDir(s.default_extract_dir);
        setPaths(p);
      })
      .catch((e) => setError(parseIpcError(e).message));
    refreshProfiles();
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

  async function handlePickToolExe() {
    const selected = await open({
      multiple: false,
      filters: [{ name: "Windows 可执行文件", extensions: ["exe"] }],
    });
    if (typeof selected === "string" && selected) {
      setToolExePath(selected);
      if (!toolName.trim()) {
        setToolName(
          toolKind === "mtool"
            ? "外置 MTool"
            : toolKind === "lunatranslator"
            ? "LunaTranslator"
            : selected.split("/").pop() ?? "外部汉化工具"
        );
      }
    }
  }

  async function handleAddProfile() {
    if (!toolName.trim() || !toolExePath.trim()) {
      setError("请填写工具名称并选择本地 .exe 文件路径。");
      return;
    }
    setError(null);
    try {
      const args = toolArgsText
        .split(/\s+/)
        .map((s) => s.trim())
        .filter(Boolean);
      await api.createMtoolProfile(toolName.trim(), toolKind, toolExePath.trim(), args, false);
      setToolName("");
      setToolExePath("");
      setToolArgsText("");
      await refreshProfiles();
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function handleSetDefaultProfile(id: string) {
    try {
      await api.setDefaultMtoolProfile(id);
      await refreshProfiles();
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function handleDeleteProfile(id: string) {
    try {
      await api.deleteMtoolProfile(id);
      await refreshProfiles();
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-semibold text-slate-100">设置</h1>
        <p className="mt-1 text-sm text-slate-400">
          配置组件下载网络代理、默认解压目录、外部汉化工具槽位以及查看当前便携/数据存储位置。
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

      {/* External MTool / LunaTranslator Profiles */}
      <section className="space-y-4 rounded-2xl border border-slate-800 bg-slate-900/60 p-6">
        <div className="flex items-center gap-2">
          <Languages className="h-5 w-5 text-butter-400" />
          <h2 className="text-lg font-semibold text-slate-100">外部汉化工具（MTool / LunaTranslator）</h2>
        </div>
        <p className="text-xs text-slate-400">
          登记你本机自备的闭源/外部翻译工具路径（ButterRunner 不下载也不分发任何闭源翻译器本体）。登记后，可在任意游戏详情页使用“启动并伴随汉化工具”，在同一 WINEPREFIX 沙盒内一起启动。
        </p>

        {profiles.length > 0 && (
          <div className="space-y-2">
            {profiles.map((prof) => (
              <div
                key={prof.id}
                className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-slate-800 bg-slate-950/60 px-4 py-3"
              >
                <div className="min-w-0">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="font-medium text-slate-100">{prof.name}</span>
                    <span className="rounded bg-slate-800 px-2 py-0.5 text-xs text-slate-300">
                      {prof.tool_kind}
                    </span>
                    <span className="rounded bg-slate-800 px-2 py-0.5 text-xs text-slate-400">
                      {prof.pe_arch}
                    </span>
                    {prof.is_default && (
                      <span className="rounded-full bg-butter-500/20 px-2 py-0.5 text-xs text-butter-300">
                        默认工具
                      </span>
                    )}
                  </div>
                  <p className="mt-1 truncate font-mono text-xs text-slate-500">{prof.exe_path}</p>
                </div>
                <div className="flex items-center gap-2">
                  {!prof.is_default && (
                    <button
                      type="button"
                      onClick={() => handleSetDefaultProfile(prof.id)}
                      className="rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-medium text-slate-200 hover:bg-slate-700"
                    >
                      设为默认
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => handleDeleteProfile(prof.id)}
                    className="inline-flex items-center gap-1 rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-1.5 text-xs font-medium text-rose-300 hover:bg-rose-500/20"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                    <span>删除</span>
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}

        <div className="space-y-3 rounded-xl border border-slate-800 bg-slate-950/50 p-4">
          <div className="grid grid-cols-1 gap-3 md:grid-cols-3">
            <input
              type="text"
              value={toolName}
              onChange={(e) => setToolName(e.target.value)}
              placeholder="槽位名称，如 外置 MTool"
              className="rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-100 placeholder-slate-500 focus:border-butter-500 focus:outline-none"
            />
            <select
              value={toolKind}
              onChange={(e) =>
                setToolKind(e.target.value as "mtool" | "lunatranslator" | "custom")
              }
              className="rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-100 focus:border-butter-500 focus:outline-none"
            >
              <option value="mtool">MTool</option>
              <option value="lunatranslator">LunaTranslator</option>
              <option value="custom">其他自定义工具</option>
            </select>
            <input
              type="text"
              value={toolArgsText}
              onChange={(e) => setToolArgsText(e.target.value)}
              placeholder="默认参数（可选）"
              className="rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-100 placeholder-slate-500 focus:border-butter-500 focus:outline-none"
            />
          </div>
          <div className="flex flex-wrap gap-3">
            <input
              type="text"
              value={toolExePath}
              onChange={(e) => setToolExePath(e.target.value)}
              placeholder="工具可执行文件路径（例如 /home/.../Tool.exe）"
              className="min-w-[240px] flex-1 rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 font-mono text-xs text-slate-100 placeholder-slate-500 focus:border-butter-500 focus:outline-none"
            />
            <button
              type="button"
              onClick={handlePickToolExe}
              className="inline-flex items-center gap-1.5 rounded-lg border border-slate-700 bg-slate-800 px-3.5 py-2 text-xs font-medium text-slate-200 hover:bg-slate-700"
            >
              <FolderOpen className="h-4 w-4" />
              <span>选择可执行文件</span>
            </button>
            <button
              type="button"
              onClick={handleAddProfile}
              className="inline-flex items-center gap-1.5 rounded-lg bg-butter-500 px-4 py-2 text-xs font-medium text-slate-950 hover:bg-butter-400"
            >
              <Plus className="h-4 w-4" />
              <span>添加工具槽位</span>
            </button>
          </div>
        </div>
      </section>

      {/* AI Translator Engine Settings (Phase 3A) */}
      <section className="space-y-4 rounded-2xl border border-slate-800 bg-slate-900/60 p-6">
        <div className="flex items-center gap-2">
          <Sparkles className="h-5 w-5 text-butter-400" />
          <h2 className="text-lg font-semibold text-slate-100">AI 翻译引擎（三路线自由切换）</h2>
        </div>
        <p className="text-xs text-slate-400">
          支持云端或本机 AIHub OpenAI 兼容接口（路线 C）、托管本地迷你大模型 llama-server（路线 A）与纯 CPU 离线 ONNX 极速机翻（路线 B）。API Key 绝不写入日志。
        </p>
        <TranslatorSettingsPanel />
      </section>

      {/* Archive Password Book */}
      <section className="space-y-4 rounded-2xl border border-slate-800 bg-slate-900/60 p-6">
        <div className="flex items-center gap-2">
          <KeyRound className="h-5 w-5 text-butter-400" />
          <h2 className="text-lg font-semibold text-slate-100">常用解压密码本</h2>
        </div>
        <p className="text-xs text-slate-400">
          仅保存在本机 SQLite 数据库中，绝不写入运行日志。导入加密压缩包时将自动按命中次数顺序尝试。
        </p>
        <PasswordBookPanel />
      </section>

      {/* Storage Paths & Portable Mode */}
      {paths && (
        <section className="space-y-4 rounded-2xl border border-slate-800 bg-slate-900/60 p-6">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <h2 className="text-lg font-semibold text-slate-100">本地数据目录与便携模式</h2>
            <span className="rounded-full border border-butter-500/30 bg-butter-500/15 px-3 py-1 text-xs font-medium text-butter-200">
              {paths.mode_label}
            </span>
          </div>

          {paths.portable_root && (
            <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-slate-800 bg-slate-950/60 px-4 py-3 text-sm">
              <div className="min-w-0">
                <div className="text-xs font-medium text-slate-400">当前便携根目录</div>
                <div className="truncate font-mono text-xs text-slate-200">
                  {paths.portable_root}
                </div>
              </div>
              <button
                type="button"
                onClick={() => openPath(paths.portable_root!).catch(() => {})}
                className="rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-medium text-slate-200 transition hover:bg-slate-700"
              >
                打开根目录
              </button>
            </div>
          )}

          {paths.legacy_xdg_db_detected && (
            <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-amber-500/30 bg-amber-500/10 px-4 py-3 text-xs text-amber-100">
              <div className="min-w-0 space-y-1">
                <div className="font-medium text-amber-200">
                  检测到旧版默认目录存在历史数据（未自动搬动）
                </div>
                <div className="truncate font-mono text-amber-200/80">
                  {paths.legacy_xdg_db_detected}
                </div>
                <div className="text-amber-100/80">
                  如需沿用旧版记录与已下载运行时，可关闭软件后手动将旧目录中的 butter.db、runtimes、prefixes 复制到当前便携目录的 data/ 下。
                </div>
              </div>
              <button
                type="button"
                onClick={() => {
                  const legacyDir = paths.legacy_xdg_db_detected!.replace(/\/butter\.db$/, "");
                  openPath(legacyDir).catch(() => {});
                }}
                className="shrink-0 rounded-lg border border-amber-400/40 bg-amber-500/20 px-3 py-1.5 text-xs font-medium text-amber-100 hover:bg-amber-500/30"
              >
                打开旧目录
              </button>
            </div>
          )}

          <div className="divide-y divide-slate-800 rounded-xl border border-slate-800 bg-slate-950/60">
            {[
              { label: "配置目录", path: paths.config_dir },
              { label: "数据库与数据目录", path: paths.data_dir },
              { label: "状态目录", path: paths.state_dir },
              { label: "WebView 缓存目录", path: paths.webview_dir },
              { label: "运行时目录", path: paths.runtimes_dir },
              { label: "开源字体目录", path: paths.fonts_dir },
              { label: "封面缩略图目录", path: paths.covers_dir },
              { label: "翻译文件备份目录", path: paths.backups_dir },
              { label: "共享与独立沙盒（Prefixes）", path: paths.prefixes_dir },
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
