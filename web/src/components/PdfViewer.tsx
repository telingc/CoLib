import { useEffect, useMemo, useRef, useState } from "react";
import * as pdfjsLib from "pdfjs-dist";
import * as pdfjsWorker from "pdfjs-dist/build/pdf.worker.mjs";
import {
  ArrowLeft,
  ChevronLeft,
  ChevronRight,
  FileText,
  Sparkles,
  ZoomIn,
  ZoomOut,
} from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import type { PdfViewPayload } from "@/lib/types";

// Register in-memory worker handler so pdfjs runs cleanly under strict `default-src 'none'` CSP
(globalThis as { pdfjsWorker?: unknown }).pdfjsWorker = pdfjsWorker;

interface PdfViewerProps {
  payload: PdfViewPayload;
  fetchPage: (bookSlug: string, page: number) => Promise<string>;
  canGoBack: boolean;
  onBack: () => void;
  onIngestChapter?: (bookSlug: string, chapterNum: number) => void;
}

function base64ToUint8Array(b64: string): Uint8Array {
  const bin = atob(b64);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) {
    bytes[i] = bin.charCodeAt(i);
  }
  return bytes;
}

export function PdfViewer({
  payload,
  fetchPage,
  canGoBack,
  onBack,
  onIngestChapter,
}: PdfViewerProps) {
  const [page, setPage] = useState<number>(payload.page || 1);
  const [pageInput, setPageInput] = useState<string>(String(payload.page || 1));
  const [zoom, setZoom] = useState<number>(1.0);
  const [loading, setLoading] = useState<boolean>(true);
  const [error, setError] = useState<string | null>(null);

  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const wrapRef = useRef<HTMLDivElement | null>(null);
  const cacheRef = useRef<Map<string, Uint8Array>>(new Map());

  useEffect(() => {
    setPage(payload.page || 1);
    setPageInput(String(payload.page || 1));
  }, [payload.book_slug, payload.page]);

  const activeChapter = useMemo(
    () =>
      (payload.chapters || []).find(
        (c) => page >= c.start_page && page <= c.end_page,
      ),
    [payload.chapters, page],
  );

  useEffect(() => {
    let cancelled = false;
    let activeRender: { cancel?: () => void } | null = null;

    async function loadAndDraw() {
      setLoading(true);
      setError(null);
      try {
        const key = `${payload.book_slug}:${page}`;
        let bytes = cacheRef.current.get(key);
        if (!bytes) {
          const b64 = await fetchPage(payload.book_slug, page);
          if (cancelled) return;
          bytes = base64ToUint8Array(b64);
          cacheRef.current.set(key, bytes);
        }

        const loadingTask = pdfjsLib.getDocument({
          data: bytes.slice(),
          useSystemFonts: true,
        });
        const doc = await loadingTask.promise;
        if (cancelled) {
          void doc.cleanup();
          void loadingTask.destroy();
          return;
        }
        const pdfPage = await doc.getPage(1);
        if (cancelled) {
          void doc.cleanup();
          void loadingTask.destroy();
          return;
        }

        const canvas = canvasRef.current;
        if (!canvas) {
          void doc.cleanup();
          void loadingTask.destroy();
          return;
        }
        const ctx = canvas.getContext("2d");
        if (!ctx) {
          void doc.cleanup();
          void loadingTask.destroy();
          return;
        }

        const containerWidth = Math.max(
          (wrapRef.current?.clientWidth || 340) - 16,
          260,
        );
        const baseViewport = pdfPage.getViewport({ scale: 1 });
        const fitScale = (containerWidth / baseViewport.width) * zoom;
        const dpr = Math.min(window.devicePixelRatio || 1, 2);
        const viewport = pdfPage.getViewport({ scale: fitScale });

        canvas.width = Math.floor(viewport.width * dpr);
        canvas.height = Math.floor(viewport.height * dpr);
        canvas.style.width = `${Math.floor(viewport.width)}px`;
        canvas.style.height = `${Math.floor(viewport.height)}px`;

        ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
        const task = pdfPage.render({ canvasContext: ctx, canvas, viewport });
        activeRender = task;
        await task.promise;
        void doc.cleanup();
        void loadingTask.destroy();
        if (!cancelled) setLoading(false);
      } catch (e) {
        if (!cancelled) {
          setError(e instanceof Error ? e.message : String(e));
          setLoading(false);
        }
      }
    }

    void loadAndDraw();

    return () => {
      cancelled = true;
      try {
        activeRender?.cancel?.();
      } catch {
        // Ignore cancellation races
      }
    };
  }, [payload.book_slug, page, zoom, fetchPage]);

  const goPage = (next: number) => {
    const clamped = Math.max(1, Math.min(payload.total_pages, next));
    setPage(clamped);
    setPageInput(String(clamped));
  };

  const PdfCanvasBody = (
    <div className="space-y-2.5">
      {/* Navigation + Zoom + Chapter Selector */}
      <div className="flex flex-wrap items-center justify-between gap-1.5">
        <div className="flex items-center gap-1">
          <Button
            variant="outline"
            size="icon-xs"
            aria-label="上一页"
            disabled={page <= 1}
            onClick={() => goPage(page - 1)}
          >
            <ChevronLeft className="size-3.5" />
          </Button>
          <form
            className="flex items-center gap-1"
            onSubmit={(ev) => {
              ev.preventDefault();
              const parsed = Number.parseInt(pageInput, 10);
              if (!Number.isNaN(parsed)) goPage(parsed);
            }}
          >
            <input
              type="text"
              inputMode="numeric"
              aria-label="页码"
              value={pageInput}
              onChange={(e) => setPageInput(e.target.value)}
              onBlur={() => {
                const parsed = Number.parseInt(pageInput, 10);
                if (!Number.isNaN(parsed)) goPage(parsed);
                else setPageInput(String(page));
              }}
              className="h-6 w-12 rounded-md border bg-background px-1.5 text-center font-mono text-[11px] tabular-nums"
            />
            <span className="font-mono text-[11px] text-muted-foreground tabular-nums">
              / {payload.total_pages}
            </span>
          </form>
          <Button
            variant="outline"
            size="icon-xs"
            aria-label="下一页"
            disabled={page >= payload.total_pages}
            onClick={() => goPage(page + 1)}
          >
            <ChevronRight className="size-3.5" />
          </Button>
        </div>

        <div className="flex items-center gap-1">
          <Button
            variant="ghost"
            size="icon-xs"
            aria-label="缩小"
            onClick={() => setZoom((z) => Math.max(0.7, +(z - 0.15).toFixed(2)))}
          >
            <ZoomOut className="size-3.5" />
          </Button>
          <span className="w-10 text-center font-mono text-[11px] text-muted-foreground tabular-nums">
            {Math.round(zoom * 100)}%
          </span>
          <Button
            variant="ghost"
            size="icon-xs"
            aria-label="放大"
            onClick={() => setZoom((z) => Math.min(2.0, +(z + 0.15).toFixed(2)))}
          >
            <ZoomIn className="size-3.5" />
          </Button>
        </div>
      </div>

      {payload.chapters && payload.chapters.length > 0 && (
        <div className="flex items-center gap-1.5">
          <select
            aria-label="章节跳转"
            value={activeChapter?.num ?? ""}
            onChange={(e) => {
              const num = Number.parseInt(e.target.value, 10);
              const ch = payload.chapters.find((c) => c.num === num);
              if (ch) goPage(ch.start_page);
            }}
            className="h-7 min-w-0 flex-1 rounded-md border bg-background px-2 text-xs"
          >
            {payload.chapters.map((ch) => (
              <option key={ch.num} value={ch.num}>
                Ch.{ch.num} {ch.title} (pp.{ch.start_page}-{ch.end_page})
              </option>
            ))}
          </select>
          {onIngestChapter &&
            activeChapter &&
            activeChapter.status !== "integrated" && (
              <Button
                variant="secondary"
                size="xs"
                className="h-7 shrink-0 px-2 text-[11px]"
                onClick={() =>
                  onIngestChapter(payload.book_slug, activeChapter.num)
                }
              >
                <Sparkles className="size-3" />
                精读此章
              </Button>
            )}
        </div>
      )}

      {/* Rendered PDF Page Canvas */}
      <div
        ref={wrapRef}
        className="relative min-h-[260px] overflow-auto rounded-lg border bg-muted/40 p-2 text-center"
      >
        {loading && (
          <div className="py-12 font-mono text-xs text-muted-foreground">
            加载第 {page} 页…
          </div>
        )}
        {error && (
          <div className="py-8 text-xs text-destructive">
            PDF 渲染失败：{error}
          </div>
        )}
        <canvas
          ref={canvasRef}
          className={
            loading || error
              ? "hidden"
              : "mx-auto block rounded-sm bg-white shadow-xs"
          }
        />
      </div>
    </div>
  );

  return (
    <Card className="mx-auto w-full max-w-4xl gap-0 overflow-hidden py-0 shadow-xs">
      <CardHeader className="border-b px-3.5 py-2.5">
        <CardTitle className="flex items-center justify-between gap-2 text-xs font-semibold sm:text-sm">
          <div className="flex min-w-0 items-center gap-2">
            {canGoBack && (
              <Button
                variant="ghost"
                size="icon-xs"
                aria-label="返回看板"
                onClick={onBack}
              >
                <ArrowLeft className="size-3.5" />
              </Button>
            )}
            <span className="truncate">{payload.title}</span>
          </div>
          <Badge variant="secondary" className="shrink-0 font-mono text-[10px] tabular-nums">
            p.{page}/{payload.total_pages}
          </Badge>
        </CardTitle>
      </CardHeader>

      <CardContent className="p-3">
        {payload.ingested_markdown ? (
          <Tabs defaultValue="pdf-page" className="gap-2.5">
            <TabsList className="grid h-8 w-full grid-cols-2">
              <TabsTrigger value="pdf-page" className="gap-1 text-xs">
                <FileText className="size-3" />
                原书页面
              </TabsTrigger>
              <TabsTrigger value="pdf-md" className="gap-1 text-xs">
                <Sparkles className="size-3" />
                已转写文本
              </TabsTrigger>
            </TabsList>
            <TabsContent value="pdf-page">{PdfCanvasBody}</TabsContent>
            <TabsContent value="pdf-md">
              <pre className="max-h-[460px] overflow-auto rounded-lg border bg-muted/30 p-3 font-sans text-xs leading-relaxed whitespace-pre-wrap">
                {payload.ingested_markdown}
              </pre>
            </TabsContent>
          </Tabs>
        ) : (
          PdfCanvasBody
        )}
      </CardContent>
    </Card>
  );
}
