import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { ArrowLeft, Loader2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { NoteCompareView, type NotePlace, type RawResult } from "@/components/NoteCompareView";
import { PdfViewer } from "@/components/PdfViewer";
import type { GraphLayout } from "@/lib/graphLayout";
import type {
  BookSummary,
  InspectPayload,
  PdfViewPayload,
  RawNoteView,
  Revisions,
} from "@/lib/types";

export type ReaderTarget =
  | { view: "note"; path: string; section?: string }
  | { view: "pdf"; book_slug: string; page?: number };

interface InlineReaderProps {
  initial: ReaderTarget;
  revision?: Revisions;
  layout?: GraphLayout;
  books: BookSummary[];
  onNotebook?: (entry: import("./notebook/types").NotebookEntry) => void;
  onAttachContext?: (label: string, text: string) => void;
  onExplain?: (text: string) => void;
  allowGaps?: boolean;
  preloaded?: InspectPayload | PdfViewPayload;
  escapeToBack?: boolean;
  viewerId?: string;
  isDark: boolean;
  onClose?: () => void;
  allowCompare?: boolean;
  // Return true when a link is a gap handled by the surrounding graph.
  onFollow?: (path: string) => boolean;
  load: (target: ReaderTarget) => Promise<InspectPayload | PdfViewPayload>;
  fetchRaw: (path: string) => Promise<RawNoteView>;
  fetchPage: (bookSlug: string, page: number) => Promise<string>;
  onDownloadBook: (bookSlug: string) => void;
  onOpenExternal: (url: string) => void;
}

function visit(target: ReaderTarget, section?: string) {
  // Two visits to the same article may start at different headings.
  const place: NotePlace = {
    section: section ?? (target.view === "note" ? target.section : undefined),
    offsets: new Map(),
  };
  // Direct links from the activity list must reopen the exact cited edition.
  if (target.view === "note" && target.path.startsWith("raw/")) {
    place.side = "raw";
    place.source = target.path;
  }
  return { target, place };
}

// Raw files are immutable. Keep concurrent requests and completed results
// scoped to this reader, including history navigation. A failed read can retry.
function useRawNotes(fetchRaw: InlineReaderProps["fetchRaw"]) {
  const pending = useRef(new Set<string>());
  const [notes, setNotes] = useState(() => new Map<string, RawResult>());
  const request = useCallback(
    async (path: string) => {
      if (pending.current.has(path)) return;
      pending.current.add(path);
      setNotes((old) => {
        if (!old.has(path)) return old;
        const next = new Map(old);
        next.delete(path);
        return next;
      });
      let result: RawResult;
      try {
        const note = await fetchRaw(path);
        if (note.path !== path) throw new Error("原稿路径与请求不符");
        result = { note };
      } catch (error) {
        result = { error: error instanceof Error ? error.message : String(error) };
      } finally {
        pending.current.delete(path);
      }
      setNotes((old) => {
        const next = new Map(old).set(path, result);
        if (next.size > 16) next.delete(next.keys().next().value!);
        return next;
      });
    },
    [fetchRaw],
  );
  return { notes, request };
}

// The caller keys this component by the selected landmark or dashboard entry.
// Related pages stay in this reader, with a local back stack.
export function InlineReader({
  initial,
  revision,
  layout,
  books,
  onAttachContext,
  onExplain,
  onNotebook,
  allowGaps = true,
  preloaded,
  escapeToBack,
  viewerId,
  isDark,
  onClose,
  allowCompare = Boolean(onClose),
  onFollow,
  load,
  fetchRaw,
  fetchPage,
  onDownloadBook,
  onOpenExternal,
}: InlineReaderProps) {
  const [history, setHistory] = useState(() => {
    const first = visit(initial);
    if (preloaded && preloaded.mode !== "pdf" && preloaded.preferred_raw) {
      first.place.side = "raw";
      first.place.source = preloaded.preferred_raw;
    }
    return [first];
  });
  const { target, place } = history[history.length - 1];
  const { notes, request } = useRawNotes(fetchRaw);
  const rev = revision ?? preloaded?.revision;
  const stamp = rev ? rev.epoch + "/" + rev.graph : "";
  const firstStamp = useRef(
    preloaded?.revision ? preloaded.revision.epoch + "/" + preloaded.revision.graph : stamp,
  );
  const [payload, setPayload] = useState(preloaded);
  const [newer, setNewer] = useState<InspectPayload>();
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);
  const checked = useRef(firstStamp.current);

  useEffect(() => {
    if (payload && (target.view === "pdf" || checked.current === stamp)) return;
    let current = true;
    load(target).then(
      (data) => {
        if (!current) return;
        setError("");
        checked.current = stamp;
        if (payload && payload.mode !== "pdf" && data.mode !== "pdf") {
          const changed =
            JSON.stringify([data.polished, data.raw_sources, data.raw_history, data.related]) !==
            JSON.stringify([
              payload.polished,
              payload.raw_sources,
              payload.raw_history,
              payload.related,
            ]);
          setNewer(changed ? data : undefined);
        } else {
          setPayload(data);
        }
      },
      (reason) => {
        if (current) setError(reason instanceof Error ? reason.message : String(reason));
      },
    );
    return () => {
      current = false;
    };
  }, [target, load, attempt, stamp, payload]);

  // Map camera movement changes the callback without changing the article.
  // Keep the Markdown link handlers stable while panning.
  const follow = useRef(onFollow);
  useLayoutEffect(() => {
    follow.current = onFollow;
  }, [onFollow]);
  const navigate = useCallback(
    (next: typeof history) => {
      const current = next[next.length - 1].target;
      if (current.view === "note" && follow.current?.(current.path)) return;
      setError("");
      setNewer(undefined);
      checked.current = firstStamp.current;
      setPayload(next.length === 1 ? preloaded : undefined);
      setHistory(next);
    },
    [preloaded],
  );
  const openRelated = useCallback(
    (path: string, section?: string) => {
      navigate([...history, visit({ view: "note", path }, section)]);
    },
    [history, navigate],
  );
  const canGoBack = history.length > 1 || Boolean(onClose);
  const onBack = useCallback(
    () => (history.length > 1 ? navigate(history.slice(0, -1)) : onClose?.()),
    [history, navigate, onClose],
  );
  useEffect(() => {
    if (!escapeToBack || !canGoBack) return;
    function escape(event: KeyboardEvent) {
      if (
        event.key !== "Escape" ||
        event.defaultPrevented ||
        event.isComposing ||
        document.querySelector("dialog[open], [data-note-menu]") ||
        (event.target instanceof Element &&
          event.target.closest("input,textarea,select,[contenteditable]"))
      )
        return;
      event.preventDefault();
      onBack();
    }
    window.addEventListener("keydown", escape);
    return () => window.removeEventListener("keydown", escape);
  }, [escapeToBack, canGoBack, onBack]);

  if (!payload) {
    return (
      <div className="space-y-3 rounded-xl bg-card p-4 text-xs">
        {canGoBack && (
          <Button variant="ghost" size="xs" onClick={onBack}>
            <ArrowLeft />
            返回
          </Button>
        )}
        {error ? (
          <div role="alert" className="flex items-center justify-between gap-2 text-destructive">
            {error}
            <Button
              variant="secondary"
              size="xs"
              onClick={() => {
                setError("");
                setAttempt(attempt + 1);
              }}
            >
              重试
            </Button>
          </div>
        ) : (
          <div
            role="status"
            className="flex items-center justify-center gap-2 py-10 text-muted-foreground"
          >
            <Loader2 className="size-4 animate-spin" />
            正在加载{target.view === "pdf" ? "教材" : "笔记"}…
          </div>
        )}
      </div>
    );
  }

  return payload.mode === "pdf" ? (
    <PdfViewer
      viewerId={payload.viewer_id ?? viewerId}
      payload={payload}
      fetchPage={fetchPage}
      canGoBack={canGoBack}
      onBack={onBack}
      onDownloadBook={onDownloadBook}
    />
  ) : (
    <>
      {(newer || error) && (
        <div
          className="mb-2 flex items-center justify-between rounded-lg bg-muted px-3 py-1.5 text-xs"
          role="status"
        >
          {error ? "无法检查笔记更新" : "这篇笔记有新版本"}
          {error ? (
            <Button
              size="xs"
              variant="ghost"
              onClick={() => {
                setError("");
                setAttempt((n) => n + 1);
              }}
            >
              重试
            </Button>
          ) : (
            <Button
              size="xs"
              variant="outline"
              onClick={() => {
                setPayload(newer);
                setNewer(undefined);
              }}
            >
              查看新版
            </Button>
          )}
        </div>
      )}
      <NoteCompareView
        payload={payload}
        isDark={isDark}
        canGoBack={canGoBack}
        onBack={onBack}
        allowCompare={allowCompare}
        layout={layout}
        books={books}
        onAttachContext={onAttachContext}
        onExplain={onExplain}
        viewerId={viewerId}
        onNotebook={onNotebook}
        allowGaps={allowGaps}
        onSelectRelated={openRelated}
        place={place}
        onOpenPdf={(book_slug, page) =>
          navigate([...history, visit({ view: "pdf", book_slug, page })])
        }
        rawNotes={notes}
        requestRaw={request}
        onOpenExternal={onOpenExternal}
      />
    </>
  );
}
