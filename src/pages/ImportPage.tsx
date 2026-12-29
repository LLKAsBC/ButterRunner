import { useState, useEffect } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  FolderOpen,
  FileArchive,
  CheckCircle2,
  ScanSearch,
  Loader2,
  KeyRound,
  Eye,
  EyeOff,
  Lock,
  MessageSquareText,
  X,
} from "lucide-react";
import {
  api,
  parseIpcError,
  SerializedError,
  ArchivePreview,
  ExtractResult,
  ScanSummary,
  formatBytes,
} from "../lib/api";
import { ErrorBanner } from "../components/ErrorBanner";
import { PasswordBookPanel } from "../components/PasswordBookPanel";

interface ImportPageProps {
  defaultExtractDir: string;
  onScanComplete: () => void;
  onSelectGame: (gameId: string) => void;
}

export function ImportPage({ defaultExtractDir, onScanComplete, onSelectGame }: ImportPageProps) {
  // Archive extraction state
  const [archivePath, setArchivePath] = useState("");
  const [encoding, setEncoding] = useState("auto");
  const [password, setPassword] = useState("");
  const [showPassword, setShowPassword] = useState(false);
  const [autoTryPasswords, setAutoTryPasswords] = useState(true);
  const [savePasswordOnSuccess, setSavePasswordOnSuccess] = useState(true);
  const [showPwdBookModal, setShowPwdBookModal] = useState(false);

  const [preview, setPreview] = useState<ArchivePreview | null>(null);
  const [destDir, setDestDir] = useState(defaultExtractDir);
  const [archiveBusy, setArchiveBusy] = useState(false);
  const [archiveError, setArchiveError] = useState<SerializedError | null>(null);
  const [extractResult, setExtractResult] = useState<ExtractResult | null>(null);

  // Directory scan state
  const [scanPath, setScanPath] = useState("");
  const [recursive, setRecursive] = useState(true);
  const [scanBusy, setScanBusy] = useState(false);
  const [scanError, setScanError] = useState<SerializedError | null>(null);
  const [scanSummary, setScanSummary] = useState<ScanSummary | null>(null);

  useEffect(() => {
    if (!destDir && defaultExtractDir) {
      setDestDir(defaultExtractDir);
    }
  }, [defaultExtractDir, destDir]);

  async function loadPreview(
    path: string,
    encOverride: string,
    pwdOverride?: string
  ) {
    setArchiveBusy(true);
    setArchiveError(null);
    setExtractResult(null);
    try {
      const usePwd = pwdOverride !== undefined ? pwdOverride : password;
      const res = await api.previewArchive(
        path,
        encOverride === "auto" ? null : encOverride,
        usePwd.trim() ? usePwd.trim() : null,
        autoTryPasswords
      );
      setPreview(res);
    } catch (e) {
      setPreview(null);
      setArchiveError(parseIpcError(e));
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
      setPassword("");
      await loadPreview(selected, "auto", "");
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
      setArchiveError({ code: "invalid_input", message: "请先选择压缩包与解压目标目录。" });
      return;
    }
    setArchiveBusy(true);
    setArchiveError(null);
    setExtractResult(null);
    try {
      const res = await api.extractArchive(
        archivePath,
        destDir,
        encoding,
        password.trim() ? password.trim() : null,
        autoTryPasswords,
        savePasswordOnSuccess
      );
      setExtractResult(res);
      setScanPath(res.extracted_dir);
      const summary = await api.scanDirectory(res.extracted_dir, true);
      setScanSummary(summary);
      onScanComplete();
    } catch (e) {
      setArchiveError(parseIpcError(e));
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
      setScanError({ code: "invalid_input", message: "请先选择需要扫描的游戏目录。" });
      return;
    }
    setScanBusy(true);
    setScanError(null);
    try {
      const res = await api.scanDirectory(scanPath.trim(), recursive);
      setScanSummary(res);
      onScanComplete();
    } catch (e) {
      setScanError(parseIpcError(e));
    } finally {
      setScanBusy(false);
    }
  }

  return (
    <div className="space-y-8">
      <div>
        <h1 className="text-2xl font-semibold text-slate-100">导入与扫描</h1>
        <p className="mt-1 text-sm text-slate-400">
          内置支持 ZIP / 7z / 7z-zstd（含 .001 分卷）与 RAR / RAR5（调用系统 unrar），并支持常用解压密码本自动尝试。
        </p>
      </div>

      {/* Section 1: Anti-garbled Archive Extraction */}
      <section className="space-y-4 rounded-2xl border border-slate-800 bg-slate-900/60 p-6">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2.5">
            <FileArchive className="h-5 w-5 text-butter-400" />
            <h2 className="text-lg font-semibold text-slate-100">
              防乱码导入压缩包（ZIP / 7Z / 7Z-ZSTD / RAR5）
            </h2>
          </div>
          <button
            type="button"
            onClick={() => setShowPwdBookModal(true)}
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-700 bg-slate-800 px-3 py-1.5 text-xs font-medium text-slate-200 hover:bg-slate-700"
          >
            <KeyRound className="h-3.5 w-3.5 text-butter-400" />
            <span>管理常用密码本</span>
          </button>
        </div>

        <div className="flex flex-wrap gap-3">
          <input
            type="text"
            value={archivePath}
            onChange={(e) => setArchivePath(e.target.value)}
            placeholder="选择压缩包或分卷首卷（.001 / .part1）路径…"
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

        {/* Password input row */}
        <div className="flex flex-wrap items-center gap-3 rounded-xl border border-slate-800 bg-slate-950/50 p-3">
          <div className="relative min-w-[220px] flex-1">
            <KeyRound className="pointer-events-none absolute left-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-slate-500" />
            <input
              type={showPassword ? "text" : "password"}
              value={password}
              onChange={(e) => setPassword(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && archivePath) loadPreview(archivePath, encoding);
              }}
              placeholder="解压密码（留空则自动尝试常用密码本）"
              className="w-full rounded-lg border border-slate-700 bg-slate-900 py-1.5 pl-8 pr-9 text-xs text-slate-100 placeholder-slate-500 focus:border-butter-500 focus:outline-none"
            />
            <button
              type="button"
              onClick={() => setShowPassword((v) => !v)}
              className="absolute right-2 top-1/2 -translate-y-1/2 text-slate-400 hover:text-slate-200"
              aria-label={showPassword ? "隐藏密码" : "显示密码"}
            >
              {showPassword ? <EyeOff className="h-3.5 w-3.5" /> : <Eye className="h-3.5 w-3.5" />}
            </button>
          </div>
          <label className="inline-flex cursor-pointer items-center gap-1.5 text-xs text-slate-300">
            <input
              type="checkbox"
              checked={autoTryPasswords}
              onChange={(e) => setAutoTryPasswords(e.target.checked)}
              className="h-3.5 w-3.5 rounded"
            />
            <span>自动尝试常用密码</span>
          </label>
          <label className="inline-flex cursor-pointer items-center gap-1.5 text-xs text-slate-300">
            <input
              type="checkbox"
              checked={savePasswordOnSuccess}
              onChange={(e) => setSavePasswordOnSuccess(e.target.checked)}
              className="h-3.5 w-3.5 rounded"
            />
            <span>成功后记住密码</span>
          </label>
        </div>

        {archiveError && (
          <ErrorBanner error={archiveError} onDismiss={() => setArchiveError(null)} />
        )}

        {preview && (
          <div className="space-y-4 rounded-xl border border-slate-800 bg-slate-950/70 p-4">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="flex flex-wrap items-center gap-2 text-sm text-slate-300">
                <span className="rounded-md bg-slate-800 px-2 py-0.5 text-xs text-butter-300">
                  {preview.engine_used}
                </span>
                <span>
                  探测编码：
                  <strong className="ml-1 font-medium text-slate-100">
                    {preview.detected_encoding_label}
                  </strong>
                </span>
                <span className="text-xs text-slate-500">
                  共 {preview.total_entries} 项
                  {preview.total_uncompressed_bytes > 0
                    ? ` · 约 ${formatBytes(preview.total_uncompressed_bytes)}`
                    : ""}
                </span>
              </div>
              {preview.archive_format === "zip" && (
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
              )}
            </div>

            {/* Archive comment (often contains password hint!) */}
            {preview.archive_comment && (
              <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-sky-500/30 bg-sky-500/10 px-3 py-2 text-xs text-sky-200">
                <div className="flex items-start gap-2">
                  <MessageSquareText className="mt-0.5 h-3.5 w-3.5 shrink-0" />
                  <span>
                    压缩包注释：<span className="font-mono text-sky-100">{preview.archive_comment}</span>
                  </span>
                </div>
                {!preview.archive_comment.includes("\n") &&
                  preview.archive_comment.length <= 32 && (
                    <button
                      type="button"
                      onClick={() => {
                        setPassword(preview.archive_comment!);
                        loadPreview(archivePath, encoding, preview.archive_comment!);
                      }}
                      className="rounded border border-sky-400/40 bg-sky-500/20 px-2.5 py-0.5 text-[11px] font-medium text-sky-100 hover:bg-sky-500/30"
                    >
                      用注释作密码重试
                    </button>
                  )}
              </div>
            )}

            {/* Encryption status */}
            {preview.is_encrypted && preview.password_needed && (
              <div className="flex items-center gap-2 rounded-lg border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-xs text-amber-200">
                <Lock className="h-3.5 w-3.5 shrink-0" />
                <span>检测到该压缩包已加密，请在上方输入正确密码后点击“重新预览”或直接解压。</span>
              </div>
            )}
            {preview.is_encrypted && !preview.password_needed && preview.matched_password && (
              <div className="flex items-center gap-2 rounded-lg border border-emerald-500/40 bg-emerald-500/10 px-3 py-2 text-xs text-emerald-200">
                <CheckCircle2 className="h-3.5 w-3.5 shrink-0" />
                <span>已自动验证可用密码，可以直接解压。</span>
              </div>
            )}

            {preview.dangerous_entries.length > 0 && (
              <ErrorBanner
                error={{
                  code: "security_violation",
                  message: `检测到不安全路径（已阻止解压）：${preview.dangerous_entries[0]}`,
                  details: preview.dangerous_entries.join("\n"),
                }}
              />
            )}

            <div className="max-h-56 overflow-auto rounded-lg border border-slate-800 bg-slate-950 p-3 font-mono text-xs leading-relaxed text-slate-300">
              {preview.entries.length === 0 ? (
                <div className="text-slate-500">暂无可预览的文件条目（如加密文件头，请先输入密码）。</div>
              ) : (
                preview.entries.map((entry, idx) => (
                  <div key={idx} className="truncate py-0.5">
                    {entry}
                  </div>
                ))
              )}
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
          <div className="flex items-start gap-2 rounded-lg border border-emerald-500/40 bg-emerald-500/10 p-3 text-sm text-emerald-200">
            <CheckCircle2 className="mt-0.5 h-4 w-4 shrink-0" />
            <div>
              解压完成（{extractResult.engine_used}，共 {extractResult.files_extracted} 个文件）：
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
          <div className="mt-4">
            <ErrorBanner error={scanError} onDismiss={() => setScanError(null)} />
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

      {/* Password Book Modal */}
      {showPwdBookModal && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm">
          <div className="max-h-[85vh] w-full max-w-2xl overflow-y-auto rounded-2xl border border-slate-700 bg-slate-900 p-6 shadow-2xl">
            <div className="mb-4 flex items-center justify-between gap-3">
              <div className="flex items-center gap-2">
                <KeyRound className="h-5 w-5 text-butter-400" />
                <h2 className="text-lg font-semibold text-slate-100">常用解压密码本</h2>
              </div>
              <button
                type="button"
                onClick={() => setShowPwdBookModal(false)}
                className="rounded-lg border border-slate-700 bg-slate-800 p-1.5 text-slate-300 hover:bg-slate-700"
                aria-label="关闭窗口"
              >
                <X className="h-4 w-4" />
              </button>
            </div>
            <PasswordBookPanel />
          </div>
        </div>
      )}
    </div>
  );
}
