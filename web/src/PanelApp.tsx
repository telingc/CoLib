import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  App,
  applyDocumentTheme,
  applyHostStyleVariables,
} from "@modelcontextprotocol/ext-apps";
import { Flame, Moon, RotateCcw, Sun, Users } from "lucide-react";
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
import {
  countDistinctMembers,
  type DashboardData,
  type DashboardMember,
  type InspectPayload,
  type PdfPageResponse,
  type PdfViewPayload,
} from "@/lib/types";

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

  const appRef = useRef<App | null>(null);
  const hasToolResultRef = useRef(false);

  useEffect(() => {
    document.documentElement.classList.toggle("dark", isDark);
  }, [isDark]);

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

    const app = new App({ name: "CoLib", version: "0.5.0" }, {});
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

  const todayCount = useMemo(() => {
    const last = heatmap[heatmap.length - 1];
    return last ? countDistinctMembers(last.entries) : 0;
  }, [heatmap]);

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
      <div className="min-h-screen bg-muted/40 p-2">
        <div className="mx-auto w-full max-w-4xl space-y-2.5">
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
            onIngestChapter={(bookId, chNum) =>
              void sendUserAction(
                `请精读入库图书馆书籍 \`${bookId}\` 的第 ${chNum} 章。`,
              )
            }
          />
        </div>
      </div>
    );
  }

  if (activeMode === "note" && noteData) {
    return (
      <div className="min-h-screen bg-muted/40 p-2">
        <div className="mx-auto w-full max-w-4xl space-y-2.5">
          <div className="flex items-center justify-between px-1">
            <span className="text-xs font-semibold tracking-tight text-muted-foreground">
              CoLib · 原稿 / 润色对照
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
          />
        </div>
      </div>
    );
  }

  return (
    <div className="min-h-screen bg-muted/40 p-2">
      <div className="mx-auto w-full max-w-[380px] space-y-2.5">
        <Card className="gap-0 overflow-hidden py-0 shadow-none">
          <div className="flex items-center justify-between px-3.5 py-2.5">
            <div className="flex items-center gap-2">
              <span className="text-sm font-semibold tracking-tight">CoLib</span>
              <Badge
                variant="secondary"
                className="gap-1 px-2 py-0.5 font-mono text-[11px] tabular-nums"
              >
                <Users className="size-3" />
                {todayCount}
              </Badge>
              <Badge
                variant="outline"
                className="gap-1 px-2 py-0.5 font-mono text-[11px] tabular-nums"
              >
                <Flame className="size-3" />
                {activeData.streak || 0}d
              </Badge>
            </div>
            <Button
              variant="ghost"
              size="icon-xs"
              aria-label="Toggle theme"
              onClick={() => setIsDark((v) => !v)}
            >
              {isDark ? <Sun className="size-3.5" /> : <Moon className="size-3.5" />}
            </Button>
          </div>
        </Card>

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
          compact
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
          compact
          onFilterMember={setFilterMemberId}
          onSelectDate={setSelectedDate}
        />

        <BountiesCard
          bounties={activeData.bounties || []}
          memberMap={memberMap}
          isDark={isDark}
          compact
          onClaim={(bid) =>
            void sendUserAction(
              `请帮我调取悬赏 ${bid} 的关联资料，我想接榜解答。`,
            )
          }
        />

        <LibraryCard
          books={activeData.books || []}
          memberMap={memberMap}
          isDark={isDark}
          compact
          onOpenBook={(bookId) => handleOpenPdf(bookId)}
          onIngestChapter={(bookId, chNum) =>
            void sendUserAction(
              `请精读入库图书馆书籍 \`${bookId}\` 的第 ${chNum} 章。`,
            )
          }
        />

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
