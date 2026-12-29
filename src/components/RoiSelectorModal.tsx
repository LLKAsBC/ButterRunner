import React, { useEffect, useRef, useState } from "react";
import { RefreshCw, X, Save, Sparkles } from "lucide-react";
import { api, parseIpcError, GameTranslatorConfig, NormalizedRoi } from "../lib/api";

interface RoiSelectorModalProps {
  gameId: string;
  mode: "configure" | "quick_area";
  onClose: () => void;
  onSaved?: (cfg: GameTranslatorConfig) => void;
  onQuickTranslated?: () => void;
}

export function RoiSelectorModal({
  gameId,
  mode,
  onClose,
  onSaved,
  onQuickTranslated,
}: RoiSelectorModalProps) {
  const [frameUrl, setFrameUrl] = useState<string | null>(null);
  const [frameDims, setFrameDims] = useState<{ w: number; h: number }>({ w: 0, h: 0 });
  const [cfg, setCfg] = useState<GameTranslatorConfig>({
    dialogue_roi: null,
    speaker_roi: null,
    prefer_vision_for_quick_area: true,
  });
  const [activeTarget, setActiveTarget] = useState<"dialogue" | "speaker">("dialogue");
  const [quickRoi, setQuickRoi] = useState<NormalizedRoi | null>(null);
  const [useVision, setUseVision] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const imgBoxRef = useRef<HTMLDivElement | null>(null);
  const dragStartRef = useRef<{ x: number; y: number } | null>(null);

  async function refreshFrame() {
    setError(null);
    try {
      const f = await api.getCapturePreviewFrame();
      setFrameUrl(f.data_url);
      setFrameDims({ w: f.width, h: f.height });
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  useEffect(() => {
    refreshFrame();
    api
      .getGameTranslatorCfg(gameId)
      .then((c) => {
        setCfg(c);
        setUseVision(c.prefer_vision_for_quick_area ?? true);
      })
      .catch(() => {});
  }, [gameId]);

  function getNormPoint(e: React.MouseEvent<HTMLDivElement>): { x: number; y: number } | null {
    const el = imgBoxRef.current;
    if (!el) return null;
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return null;
    return {
      x: Math.min(1, Math.max(0, (e.clientX - rect.left) / rect.width)),
      y: Math.min(1, Math.max(0, (e.clientY - rect.top) / rect.height)),
    };
  }

  function handleMouseDown(e: React.MouseEvent<HTMLDivElement>) {
    const pt = getNormPoint(e);
    if (!pt) return;
    dragStartRef.current = pt;
  }

  function handleMouseMove(e: React.MouseEvent<HTMLDivElement>) {
    const start = dragStartRef.current;
    if (!start) return;
    const cur = getNormPoint(e);
    if (!cur) return;
    const x = Math.min(start.x, cur.x);
    const y = Math.min(start.y, cur.y);
    const w = Math.max(0.01, Math.abs(cur.x - start.x));
    const h = Math.max(0.01, Math.abs(cur.y - start.y));
    const roi: NormalizedRoi = { x, y, w, h };

    if (mode === "quick_area") {
      setQuickRoi(roi);
    } else if (activeTarget === "dialogue") {
      setCfg((prev) => ({ ...prev, dialogue_roi: roi }));
    } else {
      setCfg((prev) => ({ ...prev, speaker_roi: roi }));
    }
  }

  function handleMouseUp() {
    dragStartRef.current = null;
  }

  async function handleSaveConfig() {
    setBusy(true);
    setError(null);
    try {
      const saved = await api.saveGameTranslatorCfg(gameId, {
        ...cfg,
        prefer_vision_for_quick_area: useVision,
      });
      onSaved?.(saved);
      onClose();
    } catch (e) {
      setError(parseIpcError(e).message);
    } finally {
      setBusy(false);
    }
  }

  async function handleRunQuickArea() {
    if (!quickRoi) {
      setError("请先在画面上拖出一个需要识别解释的局部区域。");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await api.triggerQuickAreaTranslate(gameId, quickRoi, useVision);
      onQuickTranslated?.();
      onClose();
    } catch (e) {
      setError(parseIpcError(e).message);
    } finally {
      setBusy(false);
    }
  }

  const renderRect = (roi: NormalizedRoi | null, colorClass: string, label: string) => {
    if (!roi) return null;
    return (
      <div
        className={`pointer-events-none absolute border-2 ${colorClass}`}
        style={{
          left: `${roi.x * 100}%`,
          top: `${roi.y * 100}%`,
          width: `${roi.w * 100}%`,
          height: `${roi.h * 100}%`,
        }}
      >
        <span className="absolute -top-5 left-0 rounded bg-slate-950/90 px-1.5 py-0.5 text-[10px] font-medium text-white">
          {label}
        </span>
      </div>
    );
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/80 p-4 backdrop-blur-sm">
      <div className="flex max-h-[92vh] w-full max-w-4xl flex-col overflow-hidden rounded-2xl border border-slate-700 bg-slate-900 shadow-2xl">
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-800 px-5 py-3">
          <div>
            <h3 className="text-sm font-semibold text-slate-100">
              {mode === "configure"
                ? "配置固定识别区域（归一化双框 ROI）"
                : "临时局部框选快译（含日语零基础文档解释）"}
            </h3>
            <p className="text-xs text-slate-400">
              {mode === "configure"
                ? "按窗口比例保存，全屏或缩放后自动适配不偏移。说话人框为可选。"
                : "不会覆盖固定剧情台词框，也不会混入正常剧情记忆；适合黑板、海报、单独假名密码等素材。"}
            </p>
          </div>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={refreshFrame}
              className="inline-flex items-center gap-1 rounded-lg border border-slate-700 bg-slate-800 px-2.5 py-1 text-xs text-slate-200 hover:bg-slate-700"
            >
              <RefreshCw className="h-3.5 w-3.5" />
              <span>刷新画面帧</span>
            </button>
            <button
              type="button"
              onClick={onClose}
              className="inline-flex items-center gap-1 rounded-lg border border-slate-700 bg-slate-800 px-2.5 py-1 text-xs text-slate-200 hover:bg-slate-700"
            >
              <X className="h-3.5 w-3.5" />
              <span>关闭</span>
            </button>
          </div>
        </div>

        <div className="flex-1 overflow-auto p-4">
          {error && (
            <div className="mb-3 rounded-lg border border-rose-500/40 bg-rose-500/15 px-3 py-2 text-xs text-rose-200">
              {error}
            </div>
          )}

          {mode === "configure" ? (
            <div className="mb-3 flex flex-wrap items-center gap-2 text-xs">
              <button
                type="button"
                onClick={() => setActiveTarget("dialogue")}
                className={`rounded-lg border px-3 py-1.5 font-medium ${
                  activeTarget === "dialogue"
                    ? "border-amber-400 bg-amber-500/20 text-amber-200"
                    : "border-slate-700 bg-slate-800 text-slate-300"
                }`}
              >
                正在框选：台词框（必选）
              </button>
              <button
                type="button"
                onClick={() => setActiveTarget("speaker")}
                className={`rounded-lg border px-3 py-1.5 font-medium ${
                  activeTarget === "speaker"
                    ? "border-sky-400 bg-sky-500/20 text-sky-200"
                    : "border-slate-700 bg-slate-800 text-slate-300"
                }`}
              >
                正在框选：说话人框（可选）
              </button>
              {cfg.speaker_roi && (
                <button
                  type="button"
                  onClick={() => setCfg((p) => ({ ...p, speaker_roi: null }))}
                  className="rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-slate-400 hover:text-slate-200"
                >
                  清除说话人框
                </button>
              )}
              {frameDims.w > 0 && (
                <span className="ml-auto text-slate-500">
                  窗口分辨率：{frameDims.w} × {frameDims.h}
                </span>
              )}
            </div>
          ) : (
            <div className="mb-3 flex flex-wrap items-center justify-between gap-2 text-xs">
              <label className="inline-flex cursor-pointer items-center gap-2 text-amber-200">
                <input
                  type="checkbox"
                  checked={useVision}
                  onChange={(e) => setUseVision(e.target.checked)}
                />
                <span>直接交给视觉大模型识图（推荐用于单个假名 / 艺术字，须使用路线 C 视觉模型）</span>
              </label>
              {frameDims.w > 0 && (
                <span className="text-slate-500">
                  帧尺寸：{frameDims.w} × {frameDims.h}
                </span>
              )}
            </div>
          )}

          {frameUrl ? (
            <div
              ref={imgBoxRef}
              onMouseDown={handleMouseDown}
              onMouseMove={handleMouseMove}
              onMouseUp={handleMouseUp}
              onMouseLeave={handleMouseUp}
              className="relative mx-auto w-fit cursor-crosshair select-none overflow-hidden rounded-lg border border-slate-700 bg-slate-950"
            >
              <img
                src={frameUrl}
                alt="游戏窗口实时画面"
                draggable={false}
                className="block max-h-[60vh] w-auto max-w-full"
              />
              {mode === "configure" && (
                <>
                  {renderRect(cfg.dialogue_roi, "border-amber-400 bg-amber-400/15", "台词框")}
                  {renderRect(cfg.speaker_roi, "border-sky-400 bg-sky-400/15", "说话人框")}
                </>
              )}
              {mode === "quick_area" &&
                renderRect(quickRoi, "border-emerald-400 bg-emerald-400/15", "局部快译区域")}
            </div>
          ) : (
            <div className="rounded-xl border border-dashed border-slate-700 py-16 text-center text-xs text-slate-400">
              尚未收到窗口画面帧。请先点击“授权捕获游戏窗口”并在系统弹窗选择目标游戏窗口。
            </div>
          )}
        </div>

        <div className="flex items-center justify-end gap-2.5 border-t border-slate-800 px-5 py-3">
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg border border-slate-700 bg-slate-800 px-4 py-1.5 text-xs font-medium text-slate-200 hover:bg-slate-700"
          >
            取消
          </button>
          {mode === "configure" ? (
            <button
              type="button"
              disabled={busy}
              onClick={handleSaveConfig}
              className="inline-flex items-center gap-1.5 rounded-lg bg-butter-500 px-4 py-1.5 text-xs font-semibold text-slate-950 hover:bg-butter-400 disabled:opacity-50"
            >
              <Save className="h-3.5 w-3.5" />
              <span>保存识别区域</span>
            </button>
          ) : (
            <button
              type="button"
              disabled={busy || !quickRoi}
              onClick={handleRunQuickArea}
              className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-500 px-4 py-1.5 text-xs font-semibold text-slate-950 hover:bg-emerald-400 disabled:opacity-50"
            >
              <Sparkles className="h-3.5 w-3.5" />
              <span>{busy ? "正在识别并解释…" : "立即识别并解释"}</span>
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
