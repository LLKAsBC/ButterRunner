import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  CheckCircle2,
  FolderOpen,
  KeyRound,
  Play,
  Save,
  Sparkles,
  Square,
  Trash2,
} from "lucide-react";
import {
  api,
  parseIpcError,
  ApiKeyStatus,
  InstalledRuntime,
  LlamaServerStatus,
  TranslatorSettings,
} from "../lib/api";

export function TranslatorSettingsPanel() {
  const [cfg, setCfg] = useState<TranslatorSettings | null>(null);
  const [keyStatus, setKeyStatus] = useState<ApiKeyStatus | null>(null);
  const [newApiKey, setNewApiKey] = useState("");
  const [llamaStatus, setLlamaStatus] = useState<LlamaServerStatus | null>(null);
  const [runtimes, setRuntimes] = useState<InstalledRuntime[]>([]);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  async function refresh() {
    try {
      const [s, ks, ls, rts] = await Promise.all([
        api.getTranslatorSettings(),
        api.getApiKeyStatus(),
        api.getLlamaServerStatus(),
        api.listInstalledRuntimes(),
      ]);
      setCfg(s);
      setKeyStatus(ks);
      setLlamaStatus(ls);
      setRuntimes(rts);
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  useEffect(() => {
    refresh();
  }, []);

  if (!cfg) {
    return <p className="text-xs text-slate-500">正在加载翻译引擎设置…</p>;
  }

  const showNotice = (msg: string) => {
    setNotice(msg);
    setTimeout(() => setNotice(null), 2600);
  };

  async function handleSave() {
    if (!cfg) return;
    setError(null);
    setBusy(true);
    try {
      const saved = await api.saveTranslatorSettings(cfg);
      setCfg(saved);
      if (newApiKey.trim()) {
        const ks = await api.saveApiKey(newApiKey.trim());
        setKeyStatus(ks);
        setNewApiKey("");
      }
      showNotice("翻译设置已保存");
    } catch (e) {
      setError(parseIpcError(e).message);
    } finally {
      setBusy(false);
    }
  }

  async function handleDeleteKey() {
    setError(null);
    try {
      await api.deleteApiKey();
      setKeyStatus(await api.getApiKeyStatus());
      showNotice("已清除 API Key");
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function handlePickGguf() {
    const selected = await open({
      multiple: false,
      filters: [{ name: "GGUF 模型文件", extensions: ["gguf"] }],
    });
    if (typeof selected === "string" && selected) {
      setCfg((prev) => (prev ? { ...prev, llama_model_path: selected } : prev));
    }
  }

  async function handleStartLlama() {
    setError(null);
    setBusy(true);
    try {
      await api.saveTranslatorSettings(cfg!);
      const st = await api.startLlamaServer();
      setLlamaStatus(st);
      showNotice(`本地 llama-server 已就绪（端口 ${st.port}）`);
    } catch (e) {
      setError(parseIpcError(e).message);
    } finally {
      setBusy(false);
    }
  }

  async function handleStopLlama() {
    setError(null);
    try {
      const st = await api.stopLlamaServer();
      setLlamaStatus(st);
      showNotice("本地 llama-server 已停止");
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  const hasLlamaBin = runtimes.some((r) => r.kind === "llama_server");
  const hasLlmModel = runtimes.some((r) => r.kind === "llm_model");
  const hasOrt = runtimes.some((r) => r.kind === "onnxruntime");
  const hasMtModel = runtimes.some((r) => r.kind === "mt_model");

  return (
    <div className="space-y-4">
      {error && (
        <div className="rounded-xl border border-rose-500/40 bg-rose-500/10 p-3 text-xs text-rose-200">
          {error}
        </div>
      )}
      {notice && (
        <div className="flex items-center gap-1.5 rounded-xl border border-emerald-500/40 bg-emerald-500/10 p-2.5 text-xs text-emerald-200">
          <CheckCircle2 className="h-4 w-4 shrink-0" />
          <span>{notice}</span>
        </div>
      )}

      {/* Three-route backend selector */}
      <div className="grid grid-cols-1 gap-2.5 md:grid-cols-3">
        {(
          [
            {
              key: "openai",
              title: "路线 C · OpenAI 兼容接口",
              desc: "DeepSeek / Gemini / 中转站，或本机 AIHub / Ollama",
            },
            {
              key: "local_llama",
              title: "路线 A · 托管本地迷你大模型",
              desc: "llama-server + GGUF，可纯 CPU（0 显存），支持词典与文档解释",
            },
            {
              key: "local_onnx",
              title: "路线 B · 纯 CPU 离线 ONNX 机翻",
              desc: "NLLB-200 传统直译（0 显存，最快，附带五十音假名速查）",
            },
          ] as const
        ).map((item) => {
          const active = cfg.backend === item.key;
          return (
            <button
              key={item.key}
              type="button"
              onClick={() => setCfg({ ...cfg, backend: item.key })}
              className={`rounded-xl border p-3 text-left transition ${
                active
                  ? "border-butter-500 bg-butter-500/10 text-butter-100"
                  : "border-slate-800 bg-slate-950/60 text-slate-300 hover:border-slate-700"
              }`}
            >
              <div className="text-xs font-semibold">{item.title}</div>
              <div className="mt-1 text-[11px] leading-relaxed text-slate-400">{item.desc}</div>
            </button>
          );
        })}
      </div>

      {/* Route C fields */}
      {cfg.backend === "openai" && (
        <div className="space-y-3 rounded-xl border border-slate-800 bg-slate-950/60 p-4">
          <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
            <div>
              <label className="mb-1 block text-xs text-slate-300">接口地址（Base URL）</label>
              <input
                type="text"
                value={cfg.openai_base_url}
                onChange={(e) => setCfg({ ...cfg, openai_base_url: e.target.value })}
                placeholder="例如 https://api.deepseek.com/v1 或 http://127.0.0.1:8080/v1"
                className="w-full rounded-lg border border-slate-700 bg-slate-900 px-3 py-1.5 text-xs"
              />
            </div>
            <div>
              <label className="mb-1 block text-xs text-slate-300">模型名称</label>
              <input
                type="text"
                value={cfg.openai_model}
                onChange={(e) => setCfg({ ...cfg, openai_model: e.target.value })}
                placeholder="例如 deepseek-chat / gemini-2.5-flash"
                className="w-full rounded-lg border border-slate-700 bg-slate-900 px-3 py-1.5 text-xs"
              />
            </div>
          </div>

          <div className="grid grid-cols-1 gap-3 md:grid-cols-3">
            <div className="md:col-span-2">
              <label className="mb-1 flex items-center gap-1.5 text-xs text-slate-300">
                <KeyRound className="h-3.5 w-3.5 text-butter-400" />
                <span>API Key（本机 Ollama / AIHub 可留空）</span>
              </label>
              <div className="flex gap-2">
                <input
                  type="password"
                  value={newApiKey}
                  onChange={(e) => setNewApiKey(e.target.value)}
                  placeholder={
                    keyStatus?.configured
                      ? `已保存 ${keyStatus.masked_preview}（${
                          keyStatus.backend === "keyring" ? "系统钥匙串" : "本地 0600 受限文件"
                        }），留空保留原密钥`
                      : "输入新的 API Key…"
                  }
                  className="flex-1 rounded-lg border border-slate-700 bg-slate-900 px-3 py-1.5 text-xs"
                />
                {keyStatus?.configured && (
                  <button
                    type="button"
                    onClick={handleDeleteKey}
                    className="inline-flex items-center gap-1 rounded-lg border border-rose-500/30 bg-rose-500/10 px-2.5 py-1.5 text-xs text-rose-300 hover:bg-rose-500/20"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                    <span>清除密钥</span>
                  </button>
                )}
              </div>
              {keyStatus?.backend === "file_0600" && (
                <p className="mt-1 text-[11px] text-amber-300">
                  提醒：当前桌面环境未启用系统 Secret Service，密钥已回退保存为仅当前用户可读（0600）的本地文件，绝不写入日志。
                </p>
              )}
            </div>
            <div>
              <label className="mb-1 block text-xs text-slate-300">采样温度</label>
              <input
                type="number"
                step={0.1}
                min={0}
                max={2}
                value={cfg.openai_temperature}
                onChange={(e) =>
                  setCfg({ ...cfg, openai_temperature: Number(e.target.value) || 0 })
                }
                className="w-full rounded-lg border border-slate-700 bg-slate-900 px-3 py-1.5 text-xs"
              />
            </div>
          </div>
        </div>
      )}

      {/* Route A fields */}
      {cfg.backend === "local_llama" && (
        <div className="space-y-3 rounded-xl border border-slate-800 bg-slate-950/60 p-4 text-xs">
          <div className="flex flex-wrap items-center gap-2 text-slate-300">
            <span className={hasLlamaBin ? "text-emerald-300" : "text-amber-300"}>
              llama-server：{hasLlamaBin ? "已安装" : "未安装（请到运行时管家下载）"}
            </span>
            <span className="text-slate-600">·</span>
            <span className={hasLlmModel || cfg.llama_model_path ? "text-emerald-300" : "text-amber-300"}>
              GGUF 模型：{cfg.llama_model_path ? "已手动指定" : hasLlmModel ? "已安装默认迷你模型" : "未指定"}
            </span>
          </div>

          <div className="flex flex-wrap gap-2">
            <input
              type="text"
              value={cfg.llama_model_path}
              onChange={(e) => setCfg({ ...cfg, llama_model_path: e.target.value })}
              placeholder="留空则使用运行时管家默认迷你模型，或点右侧选择本机已有 .gguf 文件…"
              className="min-w-[240px] flex-1 rounded-lg border border-slate-700 bg-slate-900 px-3 py-1.5 font-mono text-xs"
            />
            <button
              type="button"
              onClick={handlePickGguf}
              className="inline-flex items-center gap-1 rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-slate-200 hover:bg-slate-700"
            >
              <FolderOpen className="h-3.5 w-3.5" />
              <span>选择 GGUF 模型</span>
            </button>
          </div>

          <div className="grid grid-cols-1 gap-3 md:grid-cols-3">
            <label className="inline-flex items-center gap-2 text-slate-200">
              <input
                type="checkbox"
                checked={cfg.llama_force_cpu}
                onChange={(e) => setCfg({ ...cfg, llama_force_cpu: e.target.checked })}
              />
              <span>强制纯 CPU 运行（0 显存，不抢游戏显卡）</span>
            </label>
            <label className="flex items-center gap-2 text-slate-300">
              <span>端口</span>
              <input
                type="number"
                value={cfg.llama_port}
                onChange={(e) => setCfg({ ...cfg, llama_port: Number(e.target.value) || 18432 })}
                className="w-24 rounded border border-slate-700 bg-slate-900 px-2 py-1"
              />
            </label>
            <label className="flex items-center gap-2 text-slate-300">
              <span>线程数</span>
              <input
                type="number"
                min={1}
                max={64}
                value={cfg.llama_threads}
                onChange={(e) => setCfg({ ...cfg, llama_threads: Number(e.target.value) || 4 })}
                className="w-20 rounded border border-slate-700 bg-slate-900 px-2 py-1"
              />
            </label>
          </div>

          <div className="flex flex-wrap items-center gap-2.5 pt-1">
            {llamaStatus?.running ? (
              <>
                <span className="rounded-full bg-emerald-500/20 px-2.5 py-0.5 text-emerald-300">
                  运行中 · PID {llamaStatus.pid} · 端口 {llamaStatus.port}
                </span>
                <button
                  type="button"
                  onClick={handleStopLlama}
                  className="inline-flex items-center gap-1 rounded-lg bg-rose-600 px-3 py-1.5 font-medium text-white hover:bg-rose-500"
                >
                  <Square className="h-3.5 w-3.5" />
                  <span>停止本地引擎</span>
                </button>
              </>
            ) : (
              <button
                type="button"
                disabled={busy}
                onClick={handleStartLlama}
                className="inline-flex items-center gap-1 rounded-lg bg-butter-500 px-3 py-1.5 font-medium text-slate-950 hover:bg-butter-400 disabled:opacity-50"
              >
                <Play className="h-3.5 w-3.5" />
                <span>启动本地引擎</span>
              </button>
            )}
          </div>
        </div>
      )}

      {/* Route B fields */}
      {cfg.backend === "local_onnx" && (
        <div className="space-y-3 rounded-xl border border-slate-800 bg-slate-950/60 p-4 text-xs">
          <div className="flex flex-wrap items-center gap-2 text-slate-300">
            <span className={hasOrt ? "text-emerald-300" : "text-amber-300"}>
              ONNX Runtime：{hasOrt ? "已安装" : "未安装（请到运行时管家下载）"}
            </span>
            <span className="text-slate-600">·</span>
            <span className={hasMtModel ? "text-emerald-300" : "text-amber-300"}>
              NLLB-200 离线模型：{hasMtModel ? "已安装" : "未安装（请到运行时管家下载）"}
            </span>
          </div>
          <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
            <div>
              <label className="mb-1 block text-slate-300">源语言</label>
              <select
                value={cfg.onnx_src_lang}
                onChange={(e) => setCfg({ ...cfg, onnx_src_lang: e.target.value })}
                className="w-full rounded-lg border border-slate-700 bg-slate-900 px-3 py-1.5 text-xs"
              >
                <option value="jpn_Jpan">日语 (jpn_Jpan)</option>
                <option value="eng_Latn">英语 (eng_Latn)</option>
                <option value="kor_Hang">韩语 (kor_Hang)</option>
              </select>
            </div>
            <div>
              <label className="mb-1 block text-slate-300">目标语言</label>
              <select
                value={cfg.onnx_tgt_lang}
                onChange={(e) => setCfg({ ...cfg, onnx_tgt_lang: e.target.value })}
                className="w-full rounded-lg border border-slate-700 bg-slate-900 px-3 py-1.5 text-xs"
              >
                <option value="zho_Hans">简体中文 (zho_Hans)</option>
                <option value="zho_Hant">繁体中文 (zho_Hant)</option>
              </select>
            </div>
          </div>
          <p className="text-[11px] text-slate-400">
            说明：离线直译速度极快、0 显存占用，但无上下文理解；已自动接入人名词典占位符保护与五十音假名速查注释。
          </p>
        </div>
      )}

      {/* Shared trigger & memory settings */}
      <div className="grid grid-cols-1 gap-3 rounded-xl border border-slate-800 bg-slate-950/60 p-4 text-xs md:grid-cols-3">
        <div>
          <label className="mb-1 block text-slate-300">默认触发模式</label>
          <select
            value={cfg.trigger_mode}
            onChange={(e) => setCfg({ ...cfg, trigger_mode: e.target.value })}
            className="w-full rounded-lg border border-slate-700 bg-slate-900 px-3 py-1.5 text-xs"
          >
            <option value="hotkey">快捷键手动触发（默认 · 最省 Token）</option>
            <option value="auto">自动变化检测（稳定防抖）</option>
          </select>
        </div>
        <div>
          <label className="mb-1 block text-slate-300">剧情记忆句数（5～30）</label>
          <input
            type="number"
            min={5}
            max={30}
            value={cfg.context_window_size}
            onChange={(e) =>
              setCfg({ ...cfg, context_window_size: Number(e.target.value) || 15 })
            }
            className="w-full rounded-lg border border-slate-700 bg-slate-900 px-3 py-1.5 text-xs"
          />
        </div>
        <div className="flex items-end">
          <label className="inline-flex items-center gap-2 pb-1.5 text-slate-200">
            <input
              type="checkbox"
              checked={cfg.enable_notes_in_dialogue}
              onChange={(e) => setCfg({ ...cfg, enable_notes_in_dialogue: e.target.checked })}
            />
            <span>普通对话也附带文档解释</span>
          </label>
        </div>
      </div>

      <div className="flex items-center gap-3">
        <button
          type="button"
          disabled={busy}
          onClick={handleSave}
          className="inline-flex items-center gap-1.5 rounded-lg bg-butter-500 px-4 py-2 text-xs font-semibold text-slate-950 hover:bg-butter-400 disabled:opacity-50"
        >
          {busy ? <Sparkles className="h-3.5 w-3.5 animate-pulse" /> : <Save className="h-3.5 w-3.5" />}
          <span>保存翻译设置</span>
        </button>
      </div>
    </div>
  );
}
