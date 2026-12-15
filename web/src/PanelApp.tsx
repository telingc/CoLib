import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  App,
  applyDocumentTheme,
  applyHostStyleVariables,
} from "@modelcontextprotocol/ext-apps";
import { Moon, RotateCcw, Sun } from "lucide-react";
import { BountiesCard } from "@/components/BountiesCard";
import { HeatmapCard } from "@/components/HeatmapCard";
import { KnowledgeGraphCard } from "@/components/KnowledgeGraphCard";
import { LibraryCard } from "@/components/LibraryCard";
import { NoteCompareView } from "@/components/NoteCompareView";
import { PdfViewer } from "@/components/PdfViewer";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { FALLBACK_DASHBOARD } from "@/lib/sampleData";
import type {
  DashboardData,
  DashboardMember,
  FocusSyncResponse,
  InspectPayload,
  PdfPageResponse,
  PdfViewPayload,
  RawNoteView,
} from "@/lib/types";
import { cn } from "@/lib/utils";

type PanelMode = "overview" | "note" | "pdf";

function isNotePayload(sc: unknown): sc is InspectPayload {
  if (!sc || typeof sc !== "object") return false;
  const mode = (sc as { mode?: unknown }).mode;
  return mode === "note" || mode === "inspect";
}

function isPdfPayload(sc: unknown): sc is PdfViewPayload {
  if (!sc || typeof sc !== "object") return false;
  return (sc as { mode?: unknown }).mode === "pdf";
}

export function PanelApp() {
  const [activeMode, setActiveMode] = useState<PanelMode>("overview");
  const [dashData, setDashData] = useState<DashboardData | null>(null);
  const [noteData, setNoteData] = useState<InspectPayload | null>(null);
  const [pdfData, setPdfData] = useState<PdfViewPayload | null>(null);
  const [isDark, setIsDark] = useState(false);
  const [filterMemberId, setFilterMemberId] = useState<string | null>(null);
  const [selectedDate, setSelectedDate] = useState<string>("");
  const [statusError, setStatusError] = useState<string | null>(null);
  const [viewportWidth, setViewportWidth] = useState<number>(() =>
    typeof window !== "undefined" ? window.innerWidth : 420,
  );

  const appRef = useRef<App | null>(null);
  const hasToolResultRef = useRef(false);
  const lastSyncedRevRef = useRef<number | null>(null);

  useEffect(() => {
    document.documentElement.classList.toggle("dark", isDark);
  }, [isDark]);

  useEffect(() => {
    const onResize = () => setViewportWidth(window.innerWidth);
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  const isWide = viewportWidth >= 640;

  const applyStructuredContent = useCallback((sc: unknown) => {
    if (!sc || typeof sc !== "object") return;
    hasToolResultRef.current = true;
    setStatusError(null);
    if (isPdfPayload(sc)) {
      setPdfData(sc);
      setActiveMode("pdf");
    } else if (isNotePayload(sc)) {
      setNoteData(sc);
      setActiveMode("note");
    } else {
      setDashData(sc as DashboardData);
      setActiveMode("overview");
    }
  }, []);

  useEffect(() => {
    let disposed = false;

    if (window.parent === window) {
      setDashData(FALLBACK_DASHBOARD);
      return;
    }

    const app = new App({ name: "CoLib", version: "0.6.0" }, {});
    appRef.current = app;

    app.ontoolinput = () => {
      setStatusError(null);
    };

    app.ontoolresult = (result) => {
      if (disposed) return;
      if (result.structuredContent) {
        applyStructuredContent(result.structuredContent);
      }
    };

    app.onhostcontextchanged = (ctx) => {
      if (disposed) return;
      if (ctx.theme) {
        setIsDark(ctx.theme === "dark");
        applyDocumentTheme(ctx.theme);
      }
      if (ctx.styles?.variables) {
        applyHostStyleVariables(ctx.styles.variables);
      }
    };

    void (async () => {
      try {
        await app.connect();
        if (disposed) return;
        const ctx = app.getHostContext();
        if (ctx?.theme) {
          setIsDark(ctx.theme === "dark");
          applyDocumentTheme(ctx.theme);
        }
        if (ctx?.styles?.variables) {
          applyHostStyleVariables(ctx.styles.variables);
        }
        setTimeout(() => {
          if (!disposed && !hasToolResultRef.current) {
            void app
              .callServerTool({
                name: "dashboard",
                arguments: { view: "overview" },
              })
              .then((res) => {
                if (!disposed && res.structuredContent) {
                  applyStructuredContent(res.structuredContent);
                }
              })
              .catch(() => {
                // Ignore if host pushed toolresult concurrently
              });
          }
        }, 250);

        // Seed initial focus rev without hijacking the overview view
        void app
          .callServerTool({
            name: "app_focus",
            arguments: {},
          })
          .then((res) => {
            if (disposed || !res.structuredContent) return;
            const sc = res.structuredContent as unknown as FocusSyncResponse;
            if (typeof sc.rev === "number") {
              lastSyncedRevRef.current = sc.rev;
            }
          })
          .catch(() => {});
      } catch (e) {
        if (!disposed) {
          setStatusError(e instanceof Error ? e.message : String(e));
        }
      }
    })();

    return () => {
      disposed = true;
      appRef.current = null;
    };
  }, [applyStructuredContent]);

  const activeData = dashData ?? FALLBACK_DASHBOARD;

  const memberMap = useMemo(() => {
    const map: Record<string, DashboardMember> = {};
    for (const m of activeData.members || []) {
      map[m.id] = m;
    }
    return map;
  }, [activeData.members]);

  const heatmap = useMemo(() => activeData.heatmap || [], [activeData.heatmap]);

  const effectiveDate = useMemo(() => {
    if (selectedDate && heatmap.some((d) => d.date === selectedDate)) {
      return selectedDate;
    }
    return activeData.today || heatmap[heatmap.length - 1]?.date || "";
  }, [selectedDate, heatmap, activeData.today]);

  const callDashboard = useCallback(
    async (args: Record<string, unknown>) => {
      const app = appRef.current;
      if (!app) return;
      try {
        const res = await app.callServerTool({
          name: "dashboard",
          arguments: args,
        });
        if (res.isError) {
          const msg =
            res.content?.[0] && "text" in res.content[0]
              ? String(res.content[0].text)
              : "工具调用失败";
          setStatusError(msg);
          return;
        }
        if (res.structuredContent) {
          applyStructuredContent(res.structuredContent);
        }
      } catch (e) {
        setStatusError(e instanceof Error ? e.message : String(e));
      }
    },
    [applyStructuredContent],
  );

  // Lightweight focus sync: follows chat `read`/`commit` into the sidebar without fighting manual navigation
  useEffect(() => {
    if (window.parent === window) return;
    const timer = window.setInterval(() => {
      const app = appRef.current;
      if (!app || document.visibilityState !== "visible") return;
      const sinceRev = lastSyncedRevRef.current ?? 0;
      void app
        .callServerTool({
          name: "app_focus",
          arguments: { since_rev: sinceRev },
        })
        .then((res) => {
          if (!res.structuredContent) return;
          const sc = res.structuredContent as unknown as FocusSyncResponse;
          if (typeof sc.rev === "number" && sc.rev > sinceRev) {
            lastSyncedRevRef.current = sc.rev;
            if (sc.changed && sc.focus?.kind === "note" && sc.focus.target) {
              void callDashboard({ view: "note", target: sc.focus.target });
            }
          }
        })
        .catch(() => {});
    }, 2500);
    return () => window.clearInterval(timer);
  }, [callDashboard]);

  const fetchRawNote = useCallback(async (path: string): Promise<RawNoteView> => {
    const app = appRef.current;
    if (!app) {
      throw new Error("请在 Antigravity / Codex 宿主环境中打开以按需拉取原稿");
    }
    const res = await app.callServerTool({
      name: "app_raw_note",
      arguments: { path },
    });
    if (res.isError || !res.structuredContent) {
      const msg =
        res.content?.[0] && "text" in res.content[0]
          ? String(res.content[0].text)
          : "无法拉取原始笔记";
      throw new Error(msg);
    }
    return res.structuredContent as unknown as RawNoteView;
  }, []);

  const fetchPdfPage = useCallback(async (bookSlug: string, page: number) => {
    const app = appRef.current;
    if (!app) {
      throw new Error("请在 Antigravity / Codex 宿主环境中打开以加载 PDF 页");
    }
    const res = await app.callServerTool({
      name: "app_pdf_page",
      arguments: { book_slug: bookSlug, page },
    });
    if (res.isError || !res.structuredContent) {
      const msg =
        res.content?.[0] && "text" in res.content[0]
          ? String(res.content[0].text)
          : "无法读取 PDF 页面";
      throw new Error(msg);
    }
    const sc = res.structuredContent as unknown as PdfPageResponse;
    if (!sc.pdf_base64) {
      throw new Error("服务端未返回 PDF 页面数据");
    }
    return sc.pdf_base64;
  }, []);

  const sendUserAction = useCallback(async (text: string) => {
    const app = appRef.current;
    if (!app) return;
    try {
      await app.sendMessage({
        role: "user",
        content: [{ type: "text", text }],
      });
    } catch {
      // Fallback: capability absent on global surface
    }
  }, []);

  const handleInspectPath = useCallback(
    (path: string) => {
      void callDashboard({ view: "note", path });
    },
    [callDashboard],
  );

  const handleOpenPdf = useCallback(
    (bookSlug: string, page?: number) => {
      const args: Record<string, unknown> = {
        view: "pdf",
        book_slug: bookSlug,
      };
      if (page && page >= 1) args.page = page;
      void callDashboard(args);
    },
    [callDashboard],
  );

  const handleBackToOverview = useCallback(() => {
    setActiveMode("overview");
    if (!dashData) {
      void callDashboard({ view: "overview" });
    }
  }, [dashData, callDashboard]);

  if (activeMode === "pdf" && pdfData) {
    return (
      <div className="min-h-screen bg-muted/40 p-2 sm:p-4">
        <div className="mx-auto w-full max-w-5xl space-y-2.5">
          <div className="flex items-center justify-between px-1">
            <span className="text-xs font-semibold tracking-tight text-muted-foreground">
              CoLib · PDF 馆藏阅读
            </span>
            <Button
              variant="ghost"
              size="icon-xs"
              aria-label="Toggle theme"
              onClick={() => setIsDark((v) => !v)}
            >
              {isDark ? <Sun className="size-3.5" /> : <Moon className="size-3.5" />}
            </Button>
          </div>
          {statusError && (
            <div className="rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2 text-xs text-destructive">
              {statusError}
            </div>
          )}
          <PdfViewer
            payload={pdfData}
            fetchPage={fetchPdfPage}
            canGoBack
            onBack={handleBackToOverview}
            onDownloadBook={(bookId) =>
              void sendUserAction(
                `请用 CoLib 下载脚本把书籍 \`${bookId}\` 下载到我本地。`,
              )
            }
          />
        </div>
      </div>
    );
  }

  if (activeMode === "note" && noteData) {
    return (
      <div className="min-h-screen bg-muted/40 p-2 sm:p-4">
        <div className="mx-auto w-full max-w-5xl space-y-2.5">
          <div className="flex items-center justify-between px-1">
            <span className="text-xs font-semibold tracking-tight text-muted-foreground">
              CoLib · 润色 / 原始笔记
            </span>
            <Button
              variant="ghost"
              size="icon-xs"
              aria-label="Toggle theme"
              onClick={() => setIsDark((v) => !v)}
            >
              {isDark ? <Sun className="size-3.5" /> : <Moon className="size-3.5" />}
            </Button>
          </div>
          {statusError && (
            <div className="rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2 text-xs text-destructive">
              {statusError}
            </div>
          )}
          <NoteCompareView
            payload={noteData}
            isDark={isDark}
            canGoBack
            onBack={handleBackToOverview}
            onSelectRelated={handleInspectPath}
            onOpenPdf={handleOpenPdf}
            onFetchRaw={fetchRawNote}
          />
        </div>
      </div>
    );
  }

  return (
    <div className="min-h-screen bg-muted/40 p-2 sm:p-4">
      <div className="mx-auto w-full max-w-6xl space-y-3">
        <div className="flex items-center justify-between px-1">
          <span className="text-sm font-semibold tracking-tight">CoLib</span>
          <Button
            variant="ghost"
            size="icon-xs"
            aria-label="Toggle theme"
            onClick={() => setIsDark((v) => !v)}
          >
            {isDark ? <Sun className="size-3.5" /> : <Moon className="size-3.5" />}
          </Button>
        </div>

        {statusError && (
          <div className="rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2 text-xs text-destructive">
            {statusError}
          </div>
        )}

        <KnowledgeGraphCard
          graph={activeData.graph}
          memberMap={memberMap}
          filterMemberId={filterMemberId}
          isDark={isDark}
          compact={!isWide}
          onInspect={handleInspectPath}
          onOpenBook={(bookSlug) => handleOpenPdf(bookSlug)}
          onAction={(txt) => void sendUserAction(txt)}
        />

        <HeatmapCard
          members={activeData.members || []}
          memberMap={memberMap}
          heatmap={heatmap}
          filterMemberId={filterMemberId}
          selectedDate={effectiveDate}
          isDark={isDark}
          compact={!isWide}
          onFilterMember={setFilterMemberId}
          onSelectDate={setSelectedDate}
        />

        <div className={cn(isWide ? "grid items-start gap-3 lg:grid-cols-12" : "space-y-3")}>
          <div className={cn(isWide && "lg:col-span-7")}>
            <BountiesCard
              bounties={activeData.bounties || []}
              memberMap={memberMap}
              filterMemberId={filterMemberId}
              isDark={isDark}
              compact={!isWide}
              onClaim={(bid) =>
                void sendUserAction(
                  `请帮我调取悬赏 ${bid} 的关联资料，我想接榜解答。`,
                )
              }
            />
          </div>

          <div className={cn(isWide && "lg:col-span-5")}>
            <LibraryCard
              books={activeData.books || []}
              memberMap={memberMap}
              isDark={isDark}
              compact={!isWide}
              onOpenBook={(bookId) => handleOpenPdf(bookId)}
              onDownloadBook={(bookId) =>
                void sendUserAction(
                  `请用 CoLib 下载脚本把书籍 \`${bookId}\` 下载到我本地。`,
                )
              }
            />
          </div>
        </div>

        <Card className="gap-0 overflow-hidden py-0 shadow-none">
          <div className="flex items-center justify-between gap-2 bg-muted/40 px-3.5 py-2 text-[11px]">
            {activeData.latest_receipt ? (
              <>
                <div className="flex min-w-0 items-center gap-1.5">
                  <Badge
                    variant="outline"
                    className="px-1.5 py-0 font-mono text-[10px]"
                  >
                    {activeData.latest_receipt.commit_hash}
                  </Badge>
                  <span className="truncate text-muted-foreground">
                    {activeData.latest_receipt.reverted ? "已回滚 · " : ""}
                    {activeData.latest_receipt.text}
                  </span>
                </div>
                {!activeData.latest_receipt.reverted && (
                  <Button
                    variant="ghost"
                    size="xs"
                    className="h-6 gap-1 px-2 text-[11px] text-destructive hover:text-destructive"
                    onClick={() =>
                      void sendUserAction(
                        `请回滚提交 \`${activeData.latest_receipt!.commit_hash}\`。`,
                      )
                    }
                  >
                    <RotateCcw className="size-3" />
                    回滚
                  </Button>
                )}
              </>
            ) : (
              <span className="text-muted-foreground">回执：暂无</span>
            )}
          </div>
        </Card>
      </div>
    </div>
  );
}
