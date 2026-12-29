import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { Archive, FolderOpen, RotateCcw, Plus, CheckCircle2 } from "lucide-react";
import {
  api,
  parseIpcError,
  BackupManifest,
  formatBytes,
  formatDateTime,
} from "../lib/api";

interface GameBackupPanelProps {
  gameId: string;
}

export function GameBackupPanel({ gameId }: GameBackupPanelProps) {
  const [saveDirs, setSaveDirs] = useState<string[]>([]);
  const [includeHistory, setIncludeHistory] = useState(true);
  const [pendingRestorePath, setPendingRestorePath] = useState<string | null>(null);
  const [pendingPreview, setPendingPreview] = useState<BackupManifest | null>(null);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api
      .discoverSaveDirs(gameId)
      .then(setSaveDirs)
      .catch(() => {});
  }, [gameId]);

  async function handleAddSaveDir() {
    const selected = await open({ directory: true, multiple: false });
    if (typeof selected === "string" && selected) {
      setSaveDirs((prev) => (prev.includes(selected) ? prev : [...prev, selected]));
    }
  }

  async function handleExport() {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const res = await api.exportGameBackup(gameId, includeHistory, saveDirs);
      setNotice(
        `已导出备份：${res.backup_path}（${formatBytes(res.size_bytes)}，含 ${res.manifest.glossary_count} 个词条）`
      );
    } catch (e) {
      setError(parseIpcError(e).message);
    } finally {
      setBusy(false);
    }
  }

  async function handlePickRestore() {
    setError(null);
    const selected = await open({
      multiple: false,
      filters: [{ name: "ButterRunner 备份包", extensions: ["zip"] }],
    });
    if (typeof selected === "string" && selected) {
      try {
        const preview = await api.previewGameBackup(selected);
        setPendingRestorePath(selected);
        setPendingPreview(preview);
      } catch (e) {
        setError(parseIpcError(e).message);
      }
    }
  }

  async function handleConfirmRestore() {
    if (!pendingRestorePath) return;
    setBusy(true);
    setError(null);
    try {
      const res = await api.restoreGameBackup(gameId, pendingRestorePath);
      setPendingRestorePath(null);
      setPendingPreview(null);
      setNotice(
        `已恢复 ${res.restored_files} 个存档文件、合并 ${res.glossary_merged} 个词条（已自动留存恢复前备份）。`
      );
    } catch (e) {
      setError(parseIpcError(e).message);
    } finally {
      setBusy(false);
    }
  }

  return (
    <section className="space-y-4 rounded-2xl border border-slate-800 bg-slate-900/60 p-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-2">
          <Archive className="h-5 w-5 text-butter-400" />
          <h2 className="text-base font-semibold text-slate-100">存档与翻译记忆备份</h2>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            disabled={busy}
            onClick={handleExport}
            className="inline-flex items-center gap-1.5 rounded-lg bg-butter-500 px-3.5 py-1.5 text-xs font-semibold text-slate-950 hover:bg-butter-400 disabled:opacity-50"
          >
            <Archive className="h-3.5 w-3.5" />
            <span>导出备份包</span>
          </button>
          <button
            type="button"
            disabled={busy}
            onClick={handlePickRestore}
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-700 bg-slate-800 px-3.5 py-1.5 text-xs font-medium text-slate-200 hover:bg-slate-700 disabled:opacity-50"
          >
            <RotateCcw className="h-3.5 w-3.5" />
            <span>从备份包恢复</span>
          </button>
        </div>
      </div>

      {notice && (
        <div className="flex items-start gap-2 rounded-lg border border-emerald-500/30 bg-emerald-500/10 px-3 py-2 text-xs text-emerald-200">
          <CheckCircle2 className="mt-0.5 h-4 w-4 shrink-0" />
          <span className="break-all">{notice}</span>
        </div>
      )}
      {error && (
        <div className="rounded-lg border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-xs text-rose-200">
          {error}
        </div>
      )}

      <div className="space-y-2 rounded-xl border border-slate-800 bg-slate-950/60 p-3.5 text-xs">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <span className="text-slate-300">将纳入备份的存档目录（不含 API Key 与游戏本体）：</span>
          <button
            type="button"
            onClick={handleAddSaveDir}
            className="inline-flex items-center gap-1 rounded border border-slate-700 bg-slate-800 px-2.5 py-1 text-[11px] text-slate-200 hover:bg-slate-700"
          >
            <Plus className="h-3 w-3" />
            <span>补充存档目录</span>
          </button>
        </div>
        {saveDirs.length === 0 ? (
          <div className="flex items-center gap-1.5 text-slate-500">
            <FolderOpen className="h-3.5 w-3.5" />
            <span>暂未自动发现存档目录，可手动补充，或仅导出词典与翻译配置。</span>
          </div>
        ) : (
          <div className="space-y-1">
            {saveDirs.map((dir) => (
              <div
                key={dir}
                className="flex items-center justify-between gap-2 rounded bg-slate-900 px-2.5 py-1 font-mono text-[11px] text-slate-300"
              >
                <span className="truncate">{dir}</span>
                <button
                  type="button"
                  onClick={() => setSaveDirs((prev) => prev.filter((x) => x !== dir))}
                  className="shrink-0 text-slate-500 hover:text-rose-300"
                >
                  移除
                </button>
              </div>
            ))}
          </div>
        )}
        <label className="inline-flex items-center gap-2 pt-1 text-slate-300">
          <input
            type="checkbox"
            checked={includeHistory}
            onChange={(e) => setIncludeHistory(e.target.checked)}
          />
          <span>同时打包历史翻译记忆</span>
        </label>
      </div>

      {pendingPreview && (
        <div className="space-y-2.5 rounded-xl border border-amber-500/40 bg-amber-500/10 p-4 text-xs text-amber-100">
          <div className="font-semibold text-amber-200">
            确认恢复备份包：{pendingPreview.game_title}
          </div>
          <div>
            创建于 {formatDateTime(pendingPreview.created_at)} · 存档目录{" "}
            {pendingPreview.save_entries.length} 个 · 词条 {pendingPreview.glossary_count} 个 · 历史{" "}
            {pendingPreview.history_count} 条
          </div>
          <div className="text-[11px] text-amber-200/80">
            恢复前会自动把当前已有存档留存一份 pre-restore 回滚备份，且不会覆盖你已锁定的词典译名。
          </div>
          <div className="flex justify-end gap-2">
            <button
              type="button"
              onClick={() => {
                setPendingRestorePath(null);
                setPendingPreview(null);
              }}
              className="rounded border border-slate-700 bg-slate-800 px-3 py-1 text-slate-200"
            >
              取消
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={handleConfirmRestore}
              className="rounded bg-amber-500 px-3 py-1 font-semibold text-slate-950 hover:bg-amber-400"
            >
              确认恢复备份
            </button>
          </div>
        </div>
      )}
    </section>
  );
}
