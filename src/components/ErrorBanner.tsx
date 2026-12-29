import { useState } from "react";
import { ShieldAlert, ChevronDown, ChevronRight, X } from "lucide-react";
import { SerializedError } from "../lib/api";

interface ErrorBannerProps {
  error: SerializedError | string;
  onDismiss?: () => void;
}

/**
 * Renders a concise headline error at the top, collapsing long per-file details
 * behind a toggleable expander (showing at most 2 preview lines by default).
 */
export function ErrorBanner({ error, onDismiss }: ErrorBannerProps) {
  const [expanded, setExpanded] = useState(false);

  const rawMessage = typeof error === "string" ? error : error.message;
  const rawDetails = typeof error === "string" ? undefined : error.details;

  // Also split very long multi-line plain strings automatically.
  let headline = rawMessage;
  let details = rawDetails;
  if (!details && rawMessage.includes("\n")) {
    const lines = rawMessage.split("\n").filter((l) => l.trim().length > 0);
    if (lines.length > 2) {
      headline = lines[0];
      details = lines.slice(1).join("\n");
    }
  }

  const detailLines = details ? details.split("\n").filter((l) => l.trim().length > 0) : [];
  const hasDetails = detailLines.length > 0;
  const previewText = hasDetails ? detailLines.slice(0, 2).join("\n") : "";

  return (
    <div className="rounded-xl border border-rose-500/40 bg-rose-500/10 p-3.5 text-sm text-rose-100">
      <div className="flex items-start justify-between gap-3">
        <div className="flex min-w-0 flex-1 items-start gap-2.5">
          <ShieldAlert className="mt-0.5 h-4 w-4 shrink-0 text-rose-300" />
          <div className="min-w-0 flex-1 space-y-2">
            <div className="font-medium leading-snug text-rose-100">{headline}</div>

            {hasDetails && (
              <div className="space-y-1.5">
                {!expanded && (
                  <pre className="truncate whitespace-pre-wrap rounded-md bg-slate-950/50 px-2.5 py-1.5 font-mono text-xs text-rose-200/80 line-clamp-2">
                    {previewText}
                  </pre>
                )}

                <button
                  type="button"
                  onClick={() => setExpanded((v) => !v)}
                  className="inline-flex items-center gap-1 rounded-md border border-rose-400/30 bg-rose-500/15 px-2.5 py-1 text-xs font-medium text-rose-100 transition hover:bg-rose-500/25"
                >
                  {expanded ? (
                    <>
                      <ChevronDown className="h-3.5 w-3.5" />
                      <span>收起详情</span>
                    </>
                  ) : (
                    <>
                      <ChevronRight className="h-3.5 w-3.5" />
                      <span>展开完整详情（共 {detailLines.length} 行）</span>
                    </>
                  )}
                </button>

                {expanded && (
                  <pre className="max-h-56 overflow-auto whitespace-pre-wrap break-all rounded-lg border border-rose-500/25 bg-slate-950/80 p-3 font-mono text-xs leading-relaxed text-rose-200/90">
                    {details}
                  </pre>
                )}
              </div>
            )}
          </div>
        </div>

        {onDismiss && (
          <button
            type="button"
            onClick={onDismiss}
            className="shrink-0 rounded p-0.5 text-rose-300 hover:bg-rose-500/20"
            aria-label="关闭提示"
          >
            <X className="h-4 w-4" />
          </button>
        )}
      </div>
    </div>
  );
}
