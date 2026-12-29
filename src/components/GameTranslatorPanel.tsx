import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  BookOpen,
  ClipboardCheck,
  Lock,
  RefreshCw,
  Sparkles,
  Subtitles,
  Trash2,
  Unlock,
} from "lucide-react";
import {
  api,
  parseIpcError,
  BatchTranslateProgress,
  GlossaryEntry,
  TranslationHistoryEntry,
} from "../lib/api";

interface GameTranslatorPanelProps {
  gameId: string;
  hasManualTrans: boolean;
  onRefreshDetail: () => void;
}

export function GameTranslatorPanel({
  gameId,
  hasManualTrans,
  onRefreshDetail,
}: GameTranslatorPanelProps) {
  const [clipActive, setClipActive] = useState(false);
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [glossary, setGlossary] = useState<GlossaryEntry[]>([]);
  const [history, setHistory] = useState<TranslationHistoryEntry[]>([]);
  const [newSrc, setNewSrc] = useState("");
  const [newDst, setNewDst] = useState("");
  const [batchProg, setBatchProg] = useState<BatchTranslateProgress | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  async function refreshData() {
    try {
      const [st, g, h] = await Promise.all([
        api.getClipboardWatchStatus(),
        api.listGlossary(gameId),
        api.listTranslationHistory(gameId, 30),
      ]);
      setClipActive(st.active && st.game_id === gameId);
      setGlossary(g);
      setHistory(h);
    } catch {
      // ignore
    }
  }

  useEffect(() => {
    refreshData();
    const p1 = listen<BatchTranslateProgress>("translator://batch-progress", (ev) => {
      if (ev.payload.game_id === gameId) {
        setBatchProg(ev.payload);
        if (ev.payload.phase === "completed" || ev.payload.phase === "cancelled") {
          onRefreshDetail();
          refreshData();
        }
      }
    });
    return () => {
      p1.then((fn) => fn());
    };
  }, [gameId]);

  async function handleOpenOverlay() {
    setError(null);
    try {
      const warn = await api.openSubtitleOverlay(gameId);
      if (warn) setNotice(warn);
      else setNotice("已打开透明置顶字幕浮窗");
      setTimeout(() => setNotice(null), 2600);
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function handleToggleClipboard() {
    setError(null);
    try {
      const next = !clipActive;
      const st = await api.setClipboardWatch(next ? gameId : null, next);
      setClipActive(st.active);
      setNotice(st.active ? "已开启剪贴板监听（可配合任意 Hook 工具或复制文本）" : "已停止剪贴板监听");
      setTimeout(() => setNotice(null), 2600);
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function handleAddTerm() {
    if (!newSrc.trim() || !newDst.trim()) return;
    setError(null);
    try {
      await api.upsertGlossaryTerm({
        game_id: gameId,
        source_term: newSrc.trim(),
        target_term: newDst.trim(),
        category: "person",
        status: "locked",
      });
      setNewSrc("");
      setNewDst("");
      await refreshData();
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function handleToggleLock(entry: GlossaryEntry) {
    try {
      await api.setGlossaryLock(entry.id, entry.status !== "locked");
      await refreshData();
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function handleDeleteTerm(id: number) {
    try {
      await api.deleteGlossaryTerm(id);
      await refreshData();
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function handleBumpEpoch() {
    try {
      await api.bumpChapterEpoch(gameId);
      setNotice("已清空当前章节上下文记忆（旧历史仍保留供回看）");
      setTimeout(() => setNotice(null), 2600);
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function handleStartBatch() {
    setError(null);
    try {
      await api.batchTranslateManualTrans(gameId);
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  const batchRunning = batchProg?.phase === "running";
  const batchPct =
    batchProg && batchProg.total > 0
      ? Math.min(100, Math.round((batchProg.completed / batchProg.total) * 100))
      : 0;

  return (
    <section className="space-y-4 rounded-2xl border border-slate-800 bg-slate-900/60 p-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-2">
          <Sparkles className="h-5 w-5 text-butter-400" />
          <h2 className="text-base font-semibold text-slate-100">AI 实时翻译与人名词典（阶段 3A）</h2>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={handleOpenOverlay}
            className="inline-flex items-center gap-1.5 rounded-lg bg-butter-500 px-3.5 py-1.5 text-xs font-semibold text-slate-950 hover:bg-butter-400"
          >
            <Subtitles className="h-3.5 w-3.5" />
            <span>打开透明字幕浮窗</span>
          </button>
          <button
            type="button"
            onClick={handleToggleClipboard}
            className={`inline-flex items-center gap-1.5 rounded-lg border px-3 py-1.5 text-xs font-medium ${
              clipActive
                ? "border-emerald-500/40 bg-emerald-500/15 text-emerald-200"
                : "border-slate-700 bg-slate-800 text-slate-200 hover:bg-slate-700"
            }`}
          >
            <ClipboardCheck className="h-3.5 w-3.5" />
            <span>{clipActive ? "停止剪贴板监听" : "开启剪贴板监听"}</span>
          </button>
          <button
            type="button"
            onClick={() => {
              setDrawerOpen((v) => !v);
              refreshData();
            }}
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-medium text-slate-200 hover:bg-slate-700"
          >
            <BookOpen className="h-3.5 w-3.5" />
            <span>
              {drawerOpen ? "收起词典与历史" : `词典与历史 (${glossary.length} 词)`}
            </span>
          </button>
        </div>
      </div>

      {notice && (
        <div className="rounded-lg border border-emerald-500/30 bg-emerald-500/10 px-3 py-2 text-xs text-emerald-200">
          {notice}
        </div>
      )}
      {error && (
        <div className="rounded-lg border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-xs text-rose-200">
          {error}
        </div>
      )}

      <p className="text-xs text-slate-400">
        在“设置 → AI 翻译引擎”可自由切换 OpenAI 兼容接口（云端 / 本机 AIHub）、托管本地迷你大模型（llama-server + GGUF）或纯 CPU 离线 ONNX 极速机翻（NLLB-200）。
      </p>

      {/* ManualTransFile batch AI translate */}
      {hasManualTrans && (
        <div className="space-y-2 rounded-xl border border-slate-800 bg-slate-950/60 p-3.5 text-xs">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="text-slate-300">
              检测到 <span className="font-mono text-slate-100">ManualTransFile.json</span>，可用当前翻译大脑与词典批量补翻未完成条目（翻前自动备份，保留元数据键）。
            </span>
            {batchRunning ? (
              <button
                type="button"
                onClick={() => api.cancelBatchTranslateManualTrans()}
                className="rounded-lg bg-rose-600 px-3 py-1.5 font-medium text-white hover:bg-rose-500"
              >
                取消批量翻译
              </button>
            ) : (
              <button
                type="button"
                onClick={handleStartBatch}
                className="rounded-lg border border-butter-500/40 bg-butter-500/15 px-3 py-1.5 font-medium text-butter-200 hover:bg-butter-500/25"
              >
                AI 批量翻译未完成条目
              </button>
            )}
          </div>
          {batchProg && (
            <div className="space-y-1">
              <div className="flex justify-between text-[11px] text-slate-400">
                <span>{batchProg.message}</span>
                <span>{batchPct}%</span>
              </div>
              <div className="h-1.5 w-full overflow-hidden rounded-full bg-slate-800">
                <div
                  className="h-full rounded-full bg-butter-500 transition-all"
                  style={{ width: `${batchPct}%` }}
                />
              </div>
            </div>
          )}
        </div>
      )}

      {drawerOpen && (
        <div className="grid grid-cols-1 gap-4 border-t border-slate-800 pt-4 text-xs md:grid-cols-2">
          {/* Glossary */}
          <div className="space-y-2.5">
            <div className="font-medium text-slate-200">人名与专词词典（锁定后绝不被 AI 覆盖）</div>
            <div className="flex gap-2">
              <input
                type="text"
                value={newSrc}
                onChange={(e) => setNewSrc(e.target.value)}
                placeholder="原文（如 アリス）"
                className="w-28 rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs"
              />
              <input
                type="text"
                value={newDst}
                onChange={(e) => setNewDst(e.target.value)}
                placeholder="中文译名（如 艾莉丝）"
                className="flex-1 rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs"
              />
              <button
                type="button"
                onClick={handleAddTerm}
                className="rounded-lg bg-butter-500 px-3 py-1.5 font-medium text-slate-950 hover:bg-butter-400"
              >
                新增并锁定
              </button>
            </div>
            <div className="max-h-56 space-y-1.5 overflow-y-auto">
              {glossary.length === 0 ? (
                <div className="text-slate-500">暂无词条。</div>
              ) : (
                glossary.map((item) => (
                  <div
                    key={item.id}
                    className="flex items-center justify-between gap-2 rounded-lg bg-slate-950/70 px-3 py-1.5"
                  >
                    <div className="min-w-0 truncate">
                      <span className="font-mono text-slate-300">{item.source_term}</span>
                      <span className="mx-1.5 text-slate-600">→</span>
                      <span className="font-medium text-butter-200">{item.target_term}</span>
                      <span className="ml-2 text-[10px] text-slate-500">
                        {item.status === "locked" ? "已锁定" : "自动"}
                      </span>
                    </div>
                    <div className="flex shrink-0 items-center gap-1">
                      <button
                        type="button"
                        onClick={() => handleToggleLock(item)}
                        className="inline-flex items-center gap-0.5 rounded bg-slate-800 px-2 py-0.5 text-[11px] text-slate-200"
                      >
                        {item.status === "locked" ? (
                          <>
                            <Unlock className="h-3 w-3" />
                            <span>解锁</span>
                          </>
                        ) : (
                          <>
                            <Lock className="h-3 w-3" />
                            <span>锁定</span>
                          </>
                        )}
                      </button>
                      <button
                        type="button"
                        onClick={() => handleDeleteTerm(item.id)}
                        className="rounded bg-rose-500/15 p-1 text-rose-300 hover:bg-rose-500/25"
                        aria-label="删除词条"
                      >
                        <Trash2 className="h-3 w-3" />
                      </button>
                    </div>
                  </div>
                ))
              )}
            </div>
          </div>

          {/* History */}
          <div className="space-y-2.5">
            <div className="flex items-center justify-between gap-2">
              <span className="font-medium text-slate-200">近期翻译历史（{history.length}）</span>
              <button
                type="button"
                onClick={handleBumpEpoch}
                className="inline-flex items-center gap-1 rounded-lg border border-slate-700 bg-slate-800 px-2.5 py-1 text-[11px] text-slate-200 hover:bg-slate-700"
              >
                <RefreshCw className="h-3 w-3" />
                <span>清空当前章节记忆</span>
              </button>
            </div>
            <div className="max-h-56 space-y-1.5 overflow-y-auto">
              {history.length === 0 ? (
                <div className="text-slate-500">暂无翻译记录。</div>
              ) : (
                history.map((h) => (
                  <div key={h.id} className="rounded-lg bg-slate-950/70 px-3 py-1.5">
                    <div className="text-slate-100">
                      {h.speaker_dst && (
                        <span className="mr-1 text-butter-300">[{h.speaker_dst}]</span>
                      )}
                      {h.translated_text}
                    </div>
                    <div className="truncate text-[11px] text-slate-500">{h.source_text}</div>
                  </div>
                ))
              )}
            </div>
          </div>
        </div>
      )}
    </section>
  );
}
