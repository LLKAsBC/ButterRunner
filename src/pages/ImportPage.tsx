import { useState, useEffect } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { FolderOpen, FileArchive, ShieldAlert, CheckCircle2, ScanSearch, Loader2 } from "lucide-react";
import {
  api,
  parseIpcError,
  ArchivePreview,
  ExtractResult,
  ScanSummary,
  formatBytes,
} from "../lib/api";

interface ImportPageProps {
  defaultExtractDir: string;
  onScanComplete: () => void;
  onSelectGame: (gameId: string) => void;
}

export function ImportPage({ defaultExtractDir, onScanComplete, onSelectGame }: ImportPageProps) {
  // Archive extraction state
  const [archivePath, setArchivePath] = useState("");
  const [encoding, setEncoding] = useState("auto");
  const [preview, setPreview] = useState<ArchivePreview | null>(null);
  const [destDir, setDestDir] = useState(defaultExtractDir);
  const [archiveBusy, setArchiveBusy] = useState(false);
  const [archiveError, setArchiveError] = useState<string | null>(null);
  const [extractResult, setExtractResult] = useState<ExtractResult | null>(null);

  // Directory scan state
  const [scanPath, setScanPath] = useState("");
  const [recursive, setRecursive] = useState(true);
  const [scanBusy, setScanBusy] = useState(false);
  const [scanError, setScanError] = useState<string | null>(null);
  const [scanSummary, setScanSummary] = useState<ScanSummary | null>(null);

  useEffect(() => {
    if (!destDir && defaultExtractDir) {
      setDestDir(defaultExtractDir);
    }
  }, [defaultExtractDir, destDir]);

  async function loadPreview(path: string, encOverride: string) {
    setArchiveBusy(true);
    setArchiveError(null);
    setExtractResult(null);
    try {
      const res = await api.previewArchive(path, encOverride === "auto" ? null : encOverride);
      setPreview(res);
    } catch (e) {
      setPreview(null);
      setArchiveError(parseIpcError(e).message);
    } finally {
      setArchiveBusy(false);
    }
  }

  async function handlePickArchive() {
    const selected = await open({
      multiple: false,
      filters: [
        {
          name: "游戏压缩包",
          extensions: ["zip", "7z", "rar", "001", "part1", "part01"],
        },
        { name: "所有文件", extensions: ["*"] },
      ],
    });
    if (typeof selected === "string" && selected) {
      setArchivePath(selected);
      setEncoding("auto");
      await loadPreview(selected, "auto");
    }
  }

  async function handleChangeEncoding(nextEnc: string) {
    setEncoding(nextEnc);
    if (archivePath) {
      await loadPreview(archivePath, nextEnc);
    }
  }

  async function handlePickDestDir() {
    const selected = await open({ directory: true, multiple: false });
    if (typeof selected === "string" && selected) {
      setDestDir(selected);
    }
  }

  async function handleExtract() {
    if (!archivePath || !destDir) {
      setArchiveError("请先选择压缩包与解压目标目录。");
      return;
    }
    setArchiveBusy(true);
    setArchiveError(null);
    setExtractResult(null);
    try {
      const res = await api.extractArchive(archivePath, destDir, encoding);
      setExtractResult(res);
      // Automatically scan the newly extracted directory so user can immediately see/launch it.
      setScanPath(res.extracted_dir);
      const summary = await api.scanDirectory(res.extracted_dir, true);
      setScanSummary(summary);
      onScanComplete();
    } catch (e) {
      setArchiveError(parseIpcError(e).message);
    } finally {
      setArchiveBusy(false);
    }
  }

  async function handlePickScanDir() {
    const selected = await open({ directory: true, multiple: false });
    if (typeof selected === "string" && selected) {
      setScanPath(selected);
    }
  }

  async function handleScan() {
    if (!scanPath.trim()) {
      setScanError("请先选择需要扫描的游戏目录。");
      return;
    }
    setScanBusy(true);
    setScanError(null);
    try {
      const res = await api.scanDirectory(scanPath.trim(), recursive);
      setScanSummary(res);
      onScanComplete();
    } catch (e) {
      setScanError(parseIpcError(e).message);
    } finally {
      setScanBusy(false);
    }
  }

  return (
    <div className="space-y-8">
      <div>
        <h1 className="text-2xl font-semibold text-slate-100">导入与扫描</h1>
        <p className="mt-1 text-sm text-slate-400">
          支持自动探测日文 Shift-JIS / 简中 GBK / UTF-8 编码防乱码解压，以及递归扫描本地游戏目录。
        </p>
      </div>

      {/* Section 1: Anti-garbled Archive Extraction */}
      <section className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6">
        <div className="flex items-center gap-2.5">
          <FileArchive className="h-5 w-5 text-butter-400" />
          <h2 className="text-lg font-semibold text-slate-100">防乱码导入压缩包（ZIP / 7Z / RAR）</h2>
        </div>
        <p className="mt-1 text-xs text-slate-400">
          解压前会先预览包内文件名；若探测结果有误，可一键切换编码刷新预览后再解压。
        </p>

        <div className="mt-4 flex flex-wrap gap-3">
          <input
            type="text"
            value={archivePath}
            onChange={(e) => setArchivePath(e.target.value)}
            placeholder="选择压缩包路径…"
            className="min-w-[260px] flex-1 rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-100 placeholder-slate-500 focus:border-butter-500 focus:outline-none"
          />
          <button
            type="button"
            onClick={handlePickArchive}
            disabled={archiveBusy}
            className="inline-flex items-center gap-2 rounded-lg border border-slate-700 bg-slate-800 px-4 py-2 text-sm font-medium text-slate-100 transition hover:bg-slate-700 disabled:opacity-50"
          >
            <FileArchive className="h-4 w-4" />
            <span>选择压缩包</span>
          </button>
          <button
            type="button"
            onClick={() => archivePath && loadPreview(archivePath, encoding)}
            disabled={archiveBusy || !archivePath}
            className="inline-flex items-center gap-2 rounded-lg border border-slate-700 bg-slate-800 px-4 py-2 text-sm font-medium text-slate-100 transition hover:bg-slate-700 disabled:opacity-50"
          >
            <span>重新预览</span>
          </button>
        </div>

        {archiveError && (
          <div className="mt-4 flex items-start gap-2 rounded-lg border border-rose-500/40 bg-rose-500/10 p-3 text-sm text-rose-200">
            <ShieldAlert className="mt-0.5 h-4 w-4 shrink-0" />
            <span>{archiveError}</span>
          </div>
        )}

        {preview && (
          <div className="mt-5 space-y-4 rounded-xl border border-slate-800 bg-slate-950/70 p-4">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="text-sm text-slate-300">
                探测编码：
                <span className="ml-1 font-medium text-butter-300">
                  {preview.detected_encoding_label}
                </span>
                <span className="ml-2 text-xs text-slate-500">
                  置信度 {Math.round(preview.confidence * 100)}% · 共 {preview.total_entries} 项
                  {preview.total_uncompressed_bytes > 0
                    ? ` · 约 ${formatBytes(preview.total_uncompressed_bytes)}`
                    : ""}
                </span>
              </div>
              <div className="flex items-center gap-2">
                <label className="text-xs text-slate-400">文件名编码</label>
                <select
                  value={encoding}
                  onChange={(e) => handleChangeEncoding(e.target.value)}
                  className="rounded-lg border border-slate-700 bg-slate-900 px-3 py-1.5 text-xs text-slate-100 focus:border-butter-500 focus:outline-none"
                >
                  {preview.encoding_options.map((opt) => (
                    <option key={opt.value} value={opt.value}>
                      {opt.label}
                    </option>
                  ))}
                </select>
              </div>
            </div>

            {preview.dangerous_entries.length > 0 && (
              <div className="rounded-lg border border-rose-500/40 bg-rose-500/10 p-3 text-xs text-rose-200">
                检测到不安全路径（已阻止解压）：{preview.dangerous_entries[0]}
              </div>
            )}

            <div className="max-h-56 overflow-auto rounded-lg border border-slate-800 bg-slate-950 p-3 font-mono text-xs leading-relaxed text-slate-300">
              {preview.entries.map((entry, idx) => (
                <div key={idx} className="truncate py-0.5">
                  {entry}
                </div>
              ))}
              {preview.total_entries > preview.entries.length && (
                <div className="mt-1 text-slate-500">
                  …… 仅预览前 {preview.entries.length} 项（共 {preview.total_entries} 项）
                </div>
              )}
            </div>

            <div className="flex flex-wrap items-center gap-3 pt-1">
              <input
                type="text"
                value={destDir}
                onChange={(e) => setDestDir(e.target.value)}
                placeholder="解压到的上级目录（例如 ~/Games）…"
                className="min-w-[260px] flex-1 rounded-lg border border-slate-700 bg-slate-900 px-3 py-2 text-sm text-slate-100 placeholder-slate-500 focus:border-butter-500 focus:outline-none"
              />
              <button
                type="button"
                onClick={handlePickDestDir}
                className="inline-flex items-center gap-2 rounded-lg border border-slate-700 bg-slate-800 px-4 py-2 text-sm font-medium text-slate-100 transition hover:bg-slate-700"
              >
                <FolderOpen className="h-4 w-4" />
                <span>选择目录</span>
              </button>
              <button
                type="button"
                onClick={handleExtract}
                disabled={archiveBusy || preview.dangerous_entries.length > 0}
                className="inline-flex items-center gap-2 rounded-lg bg-butter-500 px-5 py-2 text-sm font-medium text-slate-950 transition hover:bg-butter-400 disabled:opacity-50"
              >
                {archiveBusy && <Loader2 className="h-4 w-4 animate-spin" />}
                <span>解压并扫描入库</span>
              </button>
            </div>
          </div>
        )}

        {extractResult && (
          <div className="mt-4 flex items-start gap-2 rounded-lg border border-emerald-500/40 bg-emerald-500/10 p-3 text-sm text-emerald-200">
            <CheckCircle2 className="mt-0.5 h-4 w-4 shrink-0" />
            <div>
              解压完成（使用编码 {extractResult.used_encoding}，共 {extractResult.files_extracted} 个文件）：
              <span className="ml-1 font-mono text-xs">{extractResult.extracted_dir}</span>
            </div>
          </div>
        )}
      </section>

      {/* Section 2: Folder Recursive Scan */}
      <section className="rounded-2xl border border-slate-800 bg-slate-900/60 p-6">
        <div className="flex items-center gap-2.5">
          <ScanSearch className="h-5 w-5 text-butter-400" />
          <h2 className="text-lg font-semibold text-slate-100">扫描本地游戏文件夹</h2>
        </div>
        <p className="mt-1 text-xs text-slate-400">
          自动识别 Kirikiri、RPG Maker 全系列、Ren'Py、Unity、Unreal、Wolf RPG 等引擎，并标记内嵌 MTool 与汉化文件。
        </p>

        <div className="mt-4 flex flex-wrap items-center gap-3">
          <input
            type="text"
            value={scanPath}
            onChange={(e) => setScanPath(e.target.value)}
            placeholder="例如 /home/mutsumi/Games"
            className="min-w-[260px] flex-1 rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-100 placeholder-slate-500 focus:border-butter-500 focus:outline-none"
          />
          <button
            type="button"
            onClick={handlePickScanDir}
            className="inline-flex items-center gap-2 rounded-lg border border-slate-700 bg-slate-800 px-4 py-2 text-sm font-medium text-slate-100 transition hover:bg-slate-700"
          >
            <FolderOpen className="h-4 w-4" />
            <span>选择文件夹</span>
          </button>
          <button
            type="button"
            onClick={handleScan}
            disabled={scanBusy}
            className="inline-flex items-center gap-2 rounded-lg bg-butter-500 px-5 py-2 text-sm font-medium text-slate-950 transition hover:bg-butter-400 disabled:opacity-50"
          >
            {scanBusy && <Loader2 className="h-4 w-4 animate-spin" />}
            <span>扫描目录</span>
          </button>
        </div>

        <label className="mt-3 inline-flex cursor-pointer items-center gap-2 text-xs text-slate-300">
          <input
            type="checkbox"
            checked={recursive}
            onChange={(e) => setRecursive(e.target.checked)}
            className="h-4 w-4 rounded"
          />
          <span>递归扫描子文件夹（遇到已识别游戏目录后自动停止下钻）</span>
        </label>

        {scanError && (
          <div className="mt-4 rounded-lg border border-rose-500/40 bg-rose-500/10 p-3 text-sm text-rose-200">
            {scanError}
          </div>
        )}

        {scanSummary && (
          <div className="mt-5 space-y-3 rounded-xl border border-slate-800 bg-slate-950/70 p-4">
            <div className="text-sm text-slate-200">
              扫描完成：发现 <strong className="text-butter-300">{scanSummary.total_found}</strong> 款游戏
              （新增 {scanSummary.newly_added} 款，更新 {scanSummary.updated} 款）。
            </div>
            {scanSummary.games.length > 0 && (
              <div className="divide-y divide-slate-800/80 rounded-lg border border-slate-800">
                {scanSummary.games.map((g) => (
                  <div
                    key={g.game_id}
                    className="flex flex-wrap items-center justify-between gap-2 px-3 py-2.5 text-sm"
                  >
                    <div className="min-w-0">
                      <div className="flex items-center gap-2">
                        <span className="truncate font-medium text-slate-100">{g.title}</span>
                        <span className="rounded bg-slate-800 px-1.5 py-0.5 text-xs text-slate-300">
                          {g.engine_label}
                        </span>
                        {g.has_embedded_mtool && (
                          <span className="rounded bg-amber-500/15 px-1.5 py-0.5 text-xs text-amber-300">
                            内置 MTool
                          </span>
                        )}
                        {g.is_new && (
                          <span className="rounded bg-emerald-500/15 px-1.5 py-0.5 text-xs text-emerald-300">
                            新增
                          </span>
                        )}
                      </div>
                      <p className="truncate text-xs text-slate-500">{g.exe_path}</p>
                    </div>
                    <button
                      type="button"
                      onClick={() => onSelectGame(g.game_id)}
                      className="rounded-lg border border-slate-700 bg-slate-800 px-3 py-1 text-xs font-medium text-slate-200 transition hover:bg-slate-700"
                    >
                      打开详情
                    </button>
                  </div>
                ))}
              </div>
            )}
          </div>
        )}
      </section>
    </div>
  );
}
