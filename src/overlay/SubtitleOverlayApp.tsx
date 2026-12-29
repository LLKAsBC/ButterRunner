import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { Lock, Unlock, Trash2, BookOpen, Send, X, RefreshCw } from "lucide-react";
import {
  api,
  parseIpcError,
  GlossaryEntry,
  TranslateOutput,
  TranslationHistoryEntry,
  TranslatorSettings,
} from "../lib/api";
import { RoiSelectorModal } from "../components/RoiSelectorModal";

interface SubtitleOverlayAppProps {
  gameId: string;
}

export function SubtitleOverlayApp({ gameId }: SubtitleOverlayAppProps) {
  const [settings, setSettings] = useState<TranslatorSettings | null>(null);
  const [current, setCurrent] = useState<TranslateOutput | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [drawerTab, setDrawerTab] = useState<"test" | "history" | "glossary">("test");
  const [clipActive, setClipActive] = useState(false);
  const [roiModal, setRoiModal] = useState<"configure" | "quick_area" | null>(null);
  const [busy, setBusy] = useState(false);

  // Manual quick-translate test input
  const [manualText, setManualText] = useState("");
  const [manualSpeaker, setManualSpeaker] = useState("");
  const [manualNotes, setManualNotes] = useState(true);

  // History & glossary
  const [history, setHistory] = useState<TranslationHistoryEntry[]>([]);
  const [glossary, setGlossary] = useState<GlossaryEntry[]>([]);
  const [newSrc, setNewSrc] = useState("");
  const [newDst, setNewDst] = useState("");

  async function refreshSideData() {
    if (!gameId) return;
    try {
      const [h, g] = await Promise.all([
        api.listTranslationHistory(gameId, 40),
        api.listGlossary(gameId),
      ]);
      setHistory(h);
      setGlossary(g);
    } catch {
      // ignore
    }
  }

  useEffect(() => {
    api.getTranslatorSettings().then(setSettings).catch(() => {});
    api.getClipboardWatchStatus().then((s) => setClipActive(s.active && s.game_id === gameId)).catch(() => {});
    refreshSideData();

    const p1 = listen<TranslateOutput>("translator://subtitle", (ev) => {
      setError(null);
      setCurrent(ev.payload);
      refreshSideData();
    });
    const p2 = listen<{ message: string }>("translator://error", (ev) => {
      setError(ev.payload.message);
    });
    const p3 = listen<{ game_id: string }>("translator://open-quick-area", (ev) => {
      if (ev.payload.game_id === gameId) {
        setRoiModal("quick_area");
      }
    });
    return () => {
      p1.then((fn) => fn());
      p2.then((fn) => fn());
      p3.then((fn) => fn());
    };
  }, [gameId]);

  async function patchOverlay(partial: Partial<TranslatorSettings>) {
    if (!settings) return;
    const next = { ...settings, ...partial };
    setSettings(next);
    try {
      await api.saveTranslatorSettings(next);
      if (
        partial.overlay_always_on_top !== undefined ||
        partial.overlay_click_through !== undefined
      ) {
        const warn = await api.updateOverlayWindowOptions(
          next.overlay_always_on_top,
          next.overlay_click_through
        );
        if (warn) setNotice(warn);
      }
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function handleTriggerNow() {
    if (!gameId) return;
    setError(null);
    setBusy(true);
    try {
      const out = await api.triggerCaptureTranslateDialogue(gameId);
      setCurrent(out);
      refreshSideData();
    } catch (e) {
      setError(parseIpcError(e).message);
    } finally {
      setBusy(false);
    }
  }

  async function handleToggleClipboard() {
    setError(null);
    try {
      const next = !clipActive;
      const st = await api.setClipboardWatch(next ? gameId : null, next);
      setClipActive(st.active);
      setNotice(st.active ? "已开始监听剪贴板" : "已暂停剪贴板监听");
      setTimeout(() => setNotice(null), 2000);
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function handleManualTranslate() {
    if (!manualText.trim() || !gameId) return;
    setBusy(true);
    setError(null);
    try {
      const out = await api.translateText({
        game_id: gameId,
        speaker_src: manualSpeaker.trim() || null,
        source_text: manualText.trim(),
        source_mode: manualNotes ? "quick_area" : "manual",
        request_notes: manualNotes,
        record_history: !manualNotes,
      });
      setCurrent(out);
      refreshSideData();
    } catch (e) {
      setError(parseIpcError(e).message);
    } finally {
      setBusy(false);
    }
  }

  async function handleAddGlossary() {
    if (!newSrc.trim() || !newDst.trim() || !gameId) return;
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
      refreshSideData();
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function handleToggleLock(entry: GlossaryEntry) {
    try {
      await api.setGlossaryLock(entry.id, entry.status !== "locked");
      refreshSideData();
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function handleDeleteTerm(id: number) {
    try {
      await api.deleteGlossaryTerm(id);
      refreshSideData();
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function handleBumpEpoch() {
    try {
      await api.bumpChapterEpoch(gameId);
      setNotice("已开启新章节记忆（历史记录仍可回看）");
      setTimeout(() => setNotice(null), 2200);
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  const opacity = settings?.overlay_opacity ?? 0.82;
  const fontSize = settings?.overlay_font_size ?? 18;
  const bilingual = settings?.overlay_bilingual ?? true;
  const showNotes = settings?.overlay_show_notes ?? true;

  return (
    <div
      className="flex h-screen flex-col rounded-2xl border border-slate-700/70 text-slate-100 shadow-2xl"
      style={{ backgroundColor: `rgba(2, 6, 23, ${opacity})` }}
    >
      {/* Drag Header */}
      <div
        data-tauri-drag-region
        className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-700/60 px-3 py-1.5 text-[11px]"
      >
        <div className="flex items-center gap-2 text-slate-300" data-tauri-drag-region>
          <span className="font-semibold text-butter-300">ButterRunner 字幕</span>
          {current && (
            <span className="rounded bg-slate-800/80 px-1.5 py-0.5 text-[10px] text-slate-400">
              {current.backend_used} · {current.latency_ms}ms
            </span>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-1">
          <button
            type="button"
            disabled={busy}
            onClick={handleTriggerNow}
            className="rounded bg-butter-500/25 px-2 py-0.5 text-butter-200 hover:bg-butter-500/35 disabled:opacity-50"
          >
            立即翻译
          </button>
          <button
            type="button"
            onClick={() => setRoiModal("quick_area")}
            className="rounded bg-emerald-500/20 px-2 py-0.5 text-emerald-200 hover:bg-emerald-500/30"
          >
            局部快译
          </button>
          <button
            type="button"
            onClick={() => patchOverlay({ overlay_bilingual: !bilingual })}
            className={`rounded px-2 py-0.5 ${
              bilingual ? "bg-butter-500/25 text-butter-200" : "bg-slate-800/70 text-slate-300"
            }`}
          >
            双语对照
          </button>
          <button
            type="button"
            onClick={() => patchOverlay({ overlay_show_notes: !showNotes })}
            className={`rounded px-2 py-0.5 ${
              showNotes ? "bg-amber-500/25 text-amber-200" : "bg-slate-800/70 text-slate-300"
            }`}
          >
            文档解释
          </button>
          <button
            type="button"
            onClick={handleToggleClipboard}
            className={`rounded px-2 py-0.5 ${
              clipActive ? "bg-emerald-500/25 text-emerald-200" : "bg-slate-800/70 text-slate-300"
            }`}
          >
            {clipActive ? "暂停剪贴板" : "监听剪贴板"}
          </button>
          <button
            type="button"
            onClick={() =>
              patchOverlay({ overlay_click_through: !(settings?.overlay_click_through ?? false) })
            }
            className={`rounded px-2 py-0.5 ${
              settings?.overlay_click_through
                ? "bg-violet-500/30 text-violet-200"
                : "bg-slate-800/70 text-slate-300"
            }`}
          >
            鼠标穿透
          </button>
          <button
            type="button"
            onClick={() => setDrawerOpen((v) => !v)}
            className={`rounded px-2 py-0.5 ${
              drawerOpen ? "bg-sky-500/25 text-sky-200" : "bg-slate-800/70 text-slate-300"
            }`}
          >
            历史与词典
          </button>
          <button
            type="button"
            onClick={() => api.closeSubtitleOverlay()}
            className="inline-flex items-center gap-0.5 rounded bg-rose-500/20 px-2 py-0.5 text-rose-200 hover:bg-rose-500/30"
          >
            <X className="h-3 w-3" />
            <span>关闭浮窗</span>
          </button>
        </div>
      </div>

      {/* Subtitle Area */}
      <div className="flex-1 overflow-y-auto px-4 py-3">
        {notice && (
          <div className="mb-2 rounded-lg bg-sky-500/15 px-2.5 py-1 text-xs text-sky-200">
            {notice}
          </div>
        )}
        {error && (
          <div className="mb-2 rounded-lg border border-rose-500/40 bg-rose-500/15 px-2.5 py-1.5 text-xs text-rose-200">
            {error}
          </div>
        )}

        {!current ? (
          <div className="py-4 text-center text-sm text-slate-400">
            等待翻译内容… 可开启“监听剪贴板”，或点右上角“历史与词典”手动粘贴一句测试。
          </div>
        ) : (
          <div className="space-y-2">
            {(current.speaker_dst || current.speaker_src) && (
              <div className="inline-flex items-center gap-1.5 rounded-full bg-butter-500/20 px-2.5 py-0.5 text-xs font-medium text-butter-200">
                <span>{current.speaker_dst ?? current.speaker_src}</span>
                {bilingual && current.speaker_dst && current.speaker_src && (
                  <span className="text-[11px] text-butter-300/70">{current.speaker_src}</span>
                )}
              </div>
            )}
            <div
              className="leading-relaxed text-slate-50"
              style={{ fontSize: `${fontSize}px`, textShadow: "0 1px 3px rgba(0,0,0,0.85)" }}
            >
              {current.translated_text}
            </div>
            {bilingual && (
              <div className="text-xs leading-relaxed text-slate-300/80">{current.source_text}</div>
            )}
            {showNotes && current.notes && (
              <div className="rounded-xl border border-amber-500/30 bg-amber-950/50 px-3 py-2 text-xs leading-relaxed text-amber-100 whitespace-pre-wrap">
                <div className="mb-0.5 flex items-center gap-1 font-medium text-amber-300">
                  <BookOpen className="h-3.5 w-3.5" />
                  <span>文档解释</span>
                </div>
                {current.notes}
              </div>
            )}
          </div>
        )}
      </div>

      {/* Expandable Drawer */}
      {drawerOpen && (
        <div className="max-h-56 overflow-y-auto border-t border-slate-700/70 bg-slate-950/90 p-3 text-xs">
          <div className="mb-2.5 flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-1.5">
              {(
                [
                  ["test", "手动快译"],
                  ["history", `历史回看 (${history.length})`],
                  ["glossary", `人名与词典 (${glossary.length})`],
                ] as const
              ).map(([key, label]) => (
                <button
                  key={key}
                  type="button"
                  onClick={() => setDrawerTab(key)}
                  className={`rounded-md px-2.5 py-1 ${
                    drawerTab === key
                      ? "bg-butter-500/20 text-butter-200"
                      : "bg-slate-900 text-slate-400 hover:text-slate-100"
                  }`}
                >
                  {label}
                </button>
              ))}
            </div>
            <div className="flex items-center gap-2 text-[11px] text-slate-400">
              <label className="inline-flex items-center gap-1">
                <span>字号</span>
                <input
                  type="range"
                  min={14}
                  max={32}
                  value={fontSize}
                  onChange={(e) => patchOverlay({ overlay_font_size: Number(e.target.value) })}
                  className="w-16"
                />
              </label>
              <label className="inline-flex items-center gap-1">
                <span>暗度</span>
                <input
                  type="range"
                  min={30}
                  max={100}
                  value={Math.round(opacity * 100)}
                  onChange={(e) => patchOverlay({ overlay_opacity: Number(e.target.value) / 100 })}
                  className="w-16"
                />
              </label>
            </div>
          </div>

          {drawerTab === "test" && (
            <div className="space-y-2">
              <div className="flex flex-wrap gap-2">
                <input
                  type="text"
                  value={manualSpeaker}
                  onChange={(e) => setManualSpeaker(e.target.value)}
                  placeholder="说话人（可选）"
                  className="w-28 rounded border border-slate-700 bg-slate-900 px-2 py-1 text-xs"
                />
                <input
                  type="text"
                  value={manualText}
                  onChange={(e) => setManualText(e.target.value)}
                  onKeyDown={(e) => e.key === "Enter" && handleManualTranslate()}
                  placeholder="粘贴一句日文，或输入 あ、い、う 测试文档解释…"
                  className="flex-1 rounded border border-slate-700 bg-slate-900 px-2.5 py-1 text-xs"
                />
                <button
                  type="button"
                  disabled={busy}
                  onClick={handleManualTranslate}
                  className="inline-flex items-center gap-1 rounded bg-butter-500 px-3 py-1 font-medium text-slate-950 disabled:opacity-50"
                >
                  <Send className="h-3 w-3" />
                  <span>{busy ? "翻译中…" : "立即翻译"}</span>
                </button>
              </div>
              <label className="inline-flex items-center gap-1.5 text-[11px] text-slate-300">
                <input
                  type="checkbox"
                  checked={manualNotes}
                  onChange={(e) => setManualNotes(e.target.checked)}
                />
                <span>局部/谜题模式：附带日语零基础文档解释（不混入剧情记忆）</span>
              </label>
            </div>
          )}

          {drawerTab === "history" && (
            <div className="space-y-2">
              <div className="flex justify-end">
                <button
                  type="button"
                  onClick={handleBumpEpoch}
                  className="inline-flex items-center gap-1 rounded border border-slate-700 bg-slate-900 px-2.5 py-1 text-[11px] text-slate-200 hover:bg-slate-800"
                >
                  <RefreshCw className="h-3 w-3" />
                  <span>清空当前章节记忆</span>
                </button>
              </div>
              {history.length === 0 ? (
                <div className="text-slate-500">暂无翻译历史。</div>
              ) : (
                history.map((h) => (
                  <div key={h.id} className="rounded-lg bg-slate-900/70 px-2.5 py-1.5">
                    <div className="text-slate-100">
                      {h.speaker_dst && (
                        <span className="mr-1.5 text-butter-300">[{h.speaker_dst}]</span>
                      )}
                      {h.translated_text}
                    </div>
                    <div className="text-[11px] text-slate-500">{h.source_text}</div>
                  </div>
                ))
              )}
            </div>
          )}

          {drawerTab === "glossary" && (
            <div className="space-y-2">
              <div className="flex flex-wrap gap-2">
                <input
                  type="text"
                  value={newSrc}
                  onChange={(e) => setNewSrc(e.target.value)}
                  placeholder="原文（如 アリス）"
                  className="w-32 rounded border border-slate-700 bg-slate-900 px-2 py-1 text-xs"
                />
                <input
                  type="text"
                  value={newDst}
                  onChange={(e) => setNewDst(e.target.value)}
                  placeholder="统一译名（如 艾莉丝）"
                  className="flex-1 rounded border border-slate-700 bg-slate-900 px-2 py-1 text-xs"
                />
                <button
                  type="button"
                  onClick={handleAddGlossary}
                  className="rounded bg-butter-500 px-3 py-1 font-medium text-slate-950"
                >
                  新增并锁定
                </button>
              </div>
              {glossary.length === 0 ? (
                <div className="text-slate-500">暂无词条。翻译时将自动登记角色名，或在此手动锁定。</div>
              ) : (
                glossary.map((g) => (
                  <div
                    key={g.id}
                    className="flex items-center justify-between gap-2 rounded-lg bg-slate-900/70 px-2.5 py-1.5"
                  >
                    <div className="min-w-0">
                      <span className="font-mono text-slate-300">{g.source_term}</span>
                      <span className="mx-1.5 text-slate-600">→</span>
                      <span className="font-medium text-butter-200">{g.target_term}</span>
                      <span className="ml-2 text-[10px] text-slate-500">
                        {g.status === "locked" ? "已锁定" : "自动"}
                      </span>
                    </div>
                    <div className="flex items-center gap-1">
                      <button
                        type="button"
                        onClick={() => handleToggleLock(g)}
                        className="inline-flex items-center gap-0.5 rounded bg-slate-800 px-2 py-0.5 text-[11px] text-slate-200"
                      >
                        {g.status === "locked" ? (
                          <>
                            <Unlock className="h-3 w-3" />
                            <span>解锁</span>
                          </>
                        ) : (
                          <>
                            <Lock className="h-3 w-3" />
                            <span>锁定译名</span>
                          </>
                        )}
                      </button>
                      <button
                        type="button"
                        onClick={() => handleDeleteTerm(g.id)}
                        className="rounded bg-rose-500/15 px-2 py-0.5 text-[11px] text-rose-300"
                      >
                        <Trash2 className="h-3 w-3" />
                      </button>
                    </div>
                  </div>
                ))
              )}
            </div>
          )}
        </div>
      )}

      {roiModal && (
        <RoiSelectorModal
          gameId={gameId}
          mode={roiModal}
          onClose={() => setRoiModal(null)}
          onQuickTranslated={() => refreshSideData()}
        />
      )}
    </div>
  );
}
