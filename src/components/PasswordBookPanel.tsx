import { useState, useEffect } from "react";
import { KeyRound, Plus, Trash2, Eye, EyeOff, Upload } from "lucide-react";
import { api, parseIpcError, ArchivePasswordEntry } from "../lib/api";
import { ErrorBanner } from "./ErrorBanner";

interface PasswordBookPanelProps {
  onChanged?: () => void;
}

export function PasswordBookPanel({ onChanged }: PasswordBookPanelProps) {
  const [entries, setEntries] = useState<ArchivePasswordEntry[]>([]);
  const [newPwd, setNewPwd] = useState("");
  const [newNote, setNewNote] = useState("");
  const [batchText, setBatchText] = useState("");
  const [showBatch, setShowBatch] = useState(false);
  const [revealedIds, setRevealedIds] = useState<Set<number>>(new Set());
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  async function refresh() {
    try {
      const list = await api.listArchivePasswords();
      setEntries(list);
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  useEffect(() => {
    refresh();
  }, []);

  async function handleAddSingle() {
    if (!newPwd.trim()) {
      setError("请输入要保存的解压密码。");
      return;
    }
    setError(null);
    try {
      await api.addArchivePassword(newPwd.trim(), newNote.trim());
      setNewPwd("");
      setNewNote("");
      await refresh();
      onChanged?.();
      setNotice("已添加到常用密码本");
      setTimeout(() => setNotice(null), 2000);
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function handleBatchAdd() {
    if (!batchText.trim()) return;
    setError(null);
    try {
      const added = await api.batchAddArchivePasswords(batchText);
      setBatchText("");
      setShowBatch(false);
      await refresh();
      onChanged?.();
      setNotice(`批量导入完成，新增 ${added} 条密码`);
      setTimeout(() => setNotice(null), 2500);
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  async function handleDelete(id: number) {
    try {
      await api.deleteArchivePassword(id);
      await refresh();
      onChanged?.();
    } catch (e) {
      setError(parseIpcError(e).message);
    }
  }

  function toggleReveal(id: number) {
    setRevealedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }

  return (
    <div className="space-y-4">
      {error && <ErrorBanner error={error} onDismiss={() => setError(null)} />}
      {notice && (
        <div className="rounded-lg border border-emerald-500/40 bg-emerald-500/10 px-3 py-2 text-xs text-emerald-200">
          {notice}
        </div>
      )}

      {/* Single add */}
      <div className="flex flex-wrap gap-2">
        <input
          type="text"
          value={newPwd}
          onChange={(e) => setNewPwd(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && handleAddSingle()}
          placeholder="常用解压密码"
          className="min-w-[160px] flex-1 rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-100 placeholder-slate-500 focus:border-butter-500 focus:outline-none"
        />
        <input
          type="text"
          value={newNote}
          onChange={(e) => setNewNote(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && handleAddSingle()}
          placeholder="备注（可选，例如来源站）"
          className="min-w-[160px] flex-1 rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-100 placeholder-slate-500 focus:border-butter-500 focus:outline-none"
        />
        <button
          type="button"
          onClick={handleAddSingle}
          className="inline-flex items-center gap-1.5 rounded-lg bg-butter-500 px-3.5 py-2 text-xs font-medium text-slate-950 hover:bg-butter-400"
        >
          <Plus className="h-4 w-4" />
          <span>添加密码</span>
        </button>
        <button
          type="button"
          onClick={() => setShowBatch((v) => !v)}
          className="inline-flex items-center gap-1.5 rounded-lg border border-slate-700 bg-slate-800 px-3.5 py-2 text-xs font-medium text-slate-200 hover:bg-slate-700"
        >
          <Upload className="h-3.5 w-3.5" />
          <span>批量导入</span>
        </button>
      </div>

      {showBatch && (
        <div className="space-y-2 rounded-xl border border-slate-800 bg-slate-950/70 p-3">
          <p className="text-xs text-slate-400">
            每行一条，支持 <code className="text-slate-200">密码</code> 或{" "}
            <code className="text-slate-200">密码 # 备注</code> 格式，自动跳过空行与重复项：
          </p>
          <textarea
            value={batchText}
            onChange={(e) => setBatchText(e.target.value)}
            rows={4}
            placeholder={"123456 # 常见数字\nexample # 某站点"}
            className="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 font-mono text-xs text-slate-100 placeholder-slate-500 focus:border-butter-500 focus:outline-none"
          />
          <div className="flex justify-end gap-2">
            <button
              type="button"
              onClick={() => setShowBatch(false)}
              className="rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs text-slate-200 hover:bg-slate-700"
            >
              取消
            </button>
            <button
              type="button"
              onClick={handleBatchAdd}
              className="rounded-lg bg-butter-500 px-3.5 py-1.5 text-xs font-medium text-slate-950 hover:bg-butter-400"
            >
              确认导入
            </button>
          </div>
        </div>
      )}

      {/* List */}
      {entries.length === 0 ? (
        <div className="rounded-xl border border-dashed border-slate-800 bg-slate-950/40 p-4 text-center text-xs text-slate-500">
          常用密码本为空。添加后，导入加密压缩包时会自动按命中次数顺序尝试。
        </div>
      ) : (
        <div className="divide-y divide-slate-800 rounded-xl border border-slate-800 bg-slate-950/60">
          {entries.map((item) => {
            const revealed = revealedIds.has(item.id);
            return (
              <div
                key={item.id}
                className="flex flex-wrap items-center justify-between gap-2 px-3.5 py-2.5 text-sm"
              >
                <div className="flex min-w-0 items-center gap-2.5">
                  <KeyRound className="h-3.5 w-3.5 shrink-0 text-butter-400" />
                  <span className="truncate font-mono text-xs text-slate-100">
                    {revealed ? item.password : "••••••••"}
                  </span>
                  {item.note && (
                    <span className="rounded bg-slate-800 px-1.5 py-0.5 text-[11px] text-slate-300">
                      {item.note}
                    </span>
                  )}
                  <span className="text-[11px] text-slate-500">命中 {item.hit_count} 次</span>
                </div>
                <div className="flex items-center gap-1.5">
                  <button
                    type="button"
                    onClick={() => toggleReveal(item.id)}
                    className="rounded-md border border-slate-700 bg-slate-800 p-1 text-slate-300 hover:bg-slate-700"
                    aria-label={revealed ? "隐藏密码" : "显示密码"}
                  >
                    {revealed ? (
                      <EyeOff className="h-3.5 w-3.5" />
                    ) : (
                      <Eye className="h-3.5 w-3.5" />
                    )}
                  </button>
                  <button
                    type="button"
                    onClick={() => handleDelete(item.id)}
                    className="inline-flex items-center gap-1 rounded-md border border-rose-500/30 bg-rose-500/10 px-2 py-1 text-xs text-rose-300 hover:bg-rose-500/20"
                  >
                    <Trash2 className="h-3 w-3" />
                    <span>删除</span>
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
