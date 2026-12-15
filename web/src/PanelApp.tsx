import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  App,
  applyDocumentTheme,
  applyHostStyleVariables,
} from "@modelcontextprotocol/ext-apps";
import { Moon, RotateCcw, Sun, X } from "lucide-react";
import { BountiesCard } from "@/components/BountiesCard";
import { HeatmapCard } from "@/components/HeatmapCard";
import { KnowledgeGraphCard } from "@/components/KnowledgeGraphCard";
import { LibraryCard } from "@/components/LibraryCard";
import { NoteCompareView } from "@/components/NoteCompareView";
import { PdfViewer } from "@/components/PdfViewer";
import { PixelWorldExplore } from "@/components/PixelWorldExplore";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { FALLBACK_DASHBOARD } from "@/lib/sampleData";
import type {
  BountyEntry,
  DashboardData,
  DashboardMember,
  FocusSyncResponse,
  InspectPayload,
  PdfPageResponse,
  PdfViewPayload,
  RawNoteView,
} from "@/lib/types";
import { cn } from "@/lib/utils";

type PanelMode = "overview" | "explore" | "note" | "pdf";

interface HostCaps {
  canSendMessage: boolean;
  canUpdateModelContext: boolean;
  canOpenLink: boolean;
}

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

  // Cross-module shared state matrix
  const [filterMemberId, setFilterMemberId] = useState<string | null>(null);
  const [hoveredMemberId, setHoveredMemberId] = useState<string | null>(null);
  const [selectedDate, setSelectedDate] = useState<string>("");
  const [hoveredDate, setHoveredDate] = useState<string | null>(null);
  const [selectedNodeId, setSelectedNodeId] = useState<string | null>(null);
  const [activeBountyId, setActiveBountyId] = useState<string | null>(null);
  const [exploreFocusSlug, setExploreFocusSlug] = useState<string | undefined>(undefined);

  // Gap -> bounty inline composer
  const [gapModalSlug, setGapModalSlug] = useState<string | null>(null);
  const [gapTitle, setGapTitle] = useState<string>("");
  const [gapCitation, setGapCitation] = useState<string>("");
  const [gapSubmitting, setGapSubmitting] = useState<boolean>(false);

  const [hostCaps, setHostCaps] = useState<HostCaps>({
    canSendMessage: false,
    canUpdateModelContext: false,
    canOpenLink: false,
  });
  const [statusError, setStatusError] = useState<string | null>(null);
  const [statusNotice, setStatusNotice] = useState<string | null>(null);
  const [viewportWidth, setViewportWidth] = useState<number>(() =>
    typeof window !== "undefined" ? window.innerWidth : 420,
  );

  const appRef = useRef<App | null>(null);
  const hasToolResultRef = useRef(false);
  const lastSyncedRevRef = useRef<number | null>(null);
  const noticeTimerRef = useRef<number | null>(null);
  const standalone = typeof window !== "undefined" && window.parent === window;

  const flashNotice = useCallback((msg: string) => {
    setStatusNotice(msg);
    if (noticeTimerRef.current) {
      window.clearTimeout(noticeTimerRef.current);
    }
    noticeTimerRef.current = window.setTimeout(() => {
      setStatusNotice(null);
    }, 2400);
  }, []);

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
      const dd = sc as DashboardData;
      setDashData(dd);
      if (dd.mode === "explore") {
        setExploreFocusSlug(dd.focus_slug);
        setActiveMode("explore");
      } else {
        setActiveMode("overview");
      }
    }
  }, []);

  useEffect(() => {
    let disposed = false;

    if (window.parent === window) {
      setDashData(FALLBACK_DASHBOARD);
      return;
    }

    const app = new App({ name: "CoLib", version: "0.3.0" }, {});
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
        const caps = app.getHostCapabilities();
        setHostCaps({
          canSendMessage: Boolean(caps?.message),
          canUpdateModelContext: Boolean(caps?.updateModelContext),
          canOpenLink: Boolean(caps?.openLinks),
        });

        const ctx = app.getHostContext();
        if (ctx?.theme) {
          setIsDark(ctx.theme === "dark");
          applyDocumentTheme(ctx.theme);
        }
        if (ctx?.styles?.variables) {
          applyHostStyleVariables(ctx.styles.variables);
        }

        const entryToolName = ctx?.toolInfo?.tool?.name;
        setTimeout(() => {
          if (!disposed && !hasToolResultRef.current) {
            const fallbackCall =
              entryToolName === "explore"
                ? app.callServerTool({ name: "explore", arguments: {} })
                : app.callServerTool({
                    name: "dashboard",
                    arguments: { view: "overview" },
                  });
            void fallbackCall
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

  // Lightweight focus sync: follows chat `read`/`commit` into the sidebar without interrupting explore mode
  useEffect(() => {
    if (window.parent === window) return;
    const timer = window.setInterval(() => {
      const app = appRef.current;
      if (!app || document.visibilityState !== "visible") return;
      if (activeMode === "explore") return;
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
  }, [callDashboard, activeMode]);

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

  const sendUserAction = useCallback(
    async (text: string, fallbackNotice?: string) => {
      const app = appRef.current;
      if (!app || !hostCaps.canSendMessage) {
        if (hostCaps.canUpdateModelContext && app) {
          try {
            await app.updateModelContext({
              content: [{ type: "text", text }],
            });
            flashNotice(fallbackNotice ?? "已写入对话上下文，可在聊天框直接发送");
            return;
          } catch {
            // Fall through
          }
        }
        flashNotice(fallbackNotice ?? "当前全屏视图独立运行，请在右侧对话中发起该操作");
        return;
      }
      try {
        await app.sendMessage({
          role: "user",
          content: [{ type: "text", text }],
        });
      } catch {
        flashNotice(fallbackNotice ?? "消息投递未生效，请在对话中直接描述");
      }
    },
    [hostCaps.canSendMessage, hostCaps.canUpdateModelContext, flashNotice],
  );

  const attachModelContext = useCallback(
    async (label: string, text: string) => {
      const app = appRef.current;
      if (!app || !hostCaps.canUpdateModelContext) return;
      try {
        await app.updateModelContext({
          content: [{ type: "text", text }],
        });
        flashNotice(`已将「${label}」加入对话上下文`);
      } catch (e) {
        setStatusError(e instanceof Error ? e.message : String(e));
      }
    },
    [hostCaps.canUpdateModelContext, flashNotice],
  );

  const handleOpenGapModal = useCallback((gapSlug: string) => {
    setGapModalSlug(gapSlug);
    setGapTitle(`补充概念页：${gapSlug}`);
    setGapCitation("");
  }, []);

  const handleSubmitGapBountyDirect = useCallback(
    async (gapSlug: string, title: string, citation?: string) => {
      const app = appRef.current;
      if (!app) {
        const nextId = `Q-${String((activeData.bounties?.length ?? 0) + 1).padStart(3, "0")}`;
        const newBounty: BountyEntry = {
          id: nextId,
          status: "open",
          author_id: activeData.members?.[0]?.id ?? "conway",
          solved_by: null,
          title,
          citation: citation ?? "",
          created_at: activeData.today,
        };
        setDashData({
          ...activeData,
          bounties: [newBounty, ...(activeData.bounties || [])],
        });
        flashNotice(`已发起悬赏 ${nextId}`);
        return;
      }

      const res = await app.callServerTool({
        name: "app_open_bounty",
        arguments: {
          title,
          citation: citation || undefined,
          gap_slug: gapSlug,
        },
      });
      if (res.isError) {
        const msg =
          res.content?.[0] && "text" in res.content[0]
            ? String(res.content[0].text)
            : "发起悬赏失败";
        setStatusError(msg);
        throw new Error(msg);
      }
      const sc = res.structuredContent as
        | { bounty_id?: string; dashboard?: DashboardData }
        | undefined;
      if (sc?.dashboard) {
        setDashData(sc.dashboard);
      }
      flashNotice(`已发布悬赏 ${sc?.bounty_id ?? ""}`.trim());
    },
    [activeData, flashNotice],
  );

  const loadNoteForDrawer = useCallback(
    async (path: string): Promise<InspectPayload> => {
      const app = appRef.current;
      if (!app) {
        throw new Error("请在 Antigravity / Codex 宿主环境中打开以查看完整笔记对照");
      }
      const res = await app.callServerTool({
        name: "dashboard",
        arguments: { view: "note", path },
      });
      if (res.isError || !res.structuredContent) {
        const msg =
          res.content?.[0] && "text" in res.content[0]
            ? String(res.content[0].text)
            : "无法加载笔记";
        throw new Error(msg);
      }
      return res.structuredContent as unknown as InspectPayload;
    },
    [],
  );

  const loadPdfForDrawer = useCallback(
    async (bookSlug: string, page?: number): Promise<PdfViewPayload> => {
      const app = appRef.current;
      if (!app) {
        throw new Error("请在 Antigravity / Codex 宿主环境中打开以在线预览 PDF");
      }
      const args: Record<string, unknown> = { view: "pdf", book_slug: bookSlug };
      if (page && page >= 1) args.page = page;
      const res = await app.callServerTool({
        name: "dashboard",
        arguments: args,
      });
      if (res.isError || !res.structuredContent) {
        const msg =
          res.content?.[0] && "text" in res.content[0]
            ? String(res.content[0].text)
            : "无法加载 PDF 视图";
        throw new Error(msg);
      }
      return res.structuredContent as unknown as PdfViewPayload;
    },
    [],
  );

  const handleSubmitGapBounty = useCallback(async () => {
    if (!gapModalSlug || !gapTitle.trim()) return;
    setGapSubmitting(true);
    setStatusError(null);
    try {
      await handleSubmitGapBountyDirect(
        gapModalSlug,
        gapTitle.trim(),
        gapCitation.trim() || undefined,
      );
      setGapModalSlug(null);
    } catch {
      // Error surfaced via statusError
    } finally {
      setGapSubmitting(false);
    }
  }, [gapModalSlug, gapTitle, gapCitation, handleSubmitGapBountyDirect]);

  const handleDirectRevert = useCallback(
    async (commitHash: string) => {
      const app = appRef.current;
      if (!app) {
        flashNotice("离线预览模式不支持回滚");
        return;
      }
      try {
        const res = await app.callServerTool({
          name: "app_revert",
          arguments: { target: commitHash },
        });
        if (res.isError) {
          const msg =
            res.content?.[0] && "text" in res.content[0]
              ? String(res.content[0].text)
              : "回滚失败";
          if (hostCaps.canSendMessage) {
            void sendUserAction(`请回滚提交 \`${commitHash}\`。`, msg);
          } else {
            setStatusError(msg);
          }
          return;
        }
        const sc = res.structuredContent as
          | { dashboard?: DashboardData; revert_commit?: string }
          | undefined;
        if (sc?.dashboard) {
          setDashData(sc.dashboard);
        }
        flashNotice(`已回滚至 ${sc?.revert_commit ?? "新提交"}`);
      } catch (e) {
        setStatusError(e instanceof Error ? e.message : String(e));
      }
    },
    [hostCaps.canSendMessage, sendUserAction, flashNotice],
  );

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

  if (activeMode === "explore") {
    return (
      <PixelWorldExplore
        data={activeData}
        memberMap={memberMap}
        isDark={isDark}
        focusSlug={exploreFocusSlug}
        onExitExplore={handleBackToOverview}
        onLoadNote={appRef.current ? loadNoteForDrawer : undefined}
        onFetchRaw={appRef.current ? fetchRawNote : undefined}
        onLoadPdf={appRef.current ? loadPdfForDrawer : undefined}
        onFetchPdfPage={appRef.current ? fetchPdfPage : undefined}
        onDownloadBook={(bookId) =>
          void sendUserAction(
            `请用 CoLib 下载脚本把书籍 \`${bookId}\` 下载到我本地。`,
          )
        }
        onOpenGapBounty={handleSubmitGapBountyDirect}
        onClaimBounty={(bid) =>
          void sendUserAction(
            `请帮我调取悬赏 ${bid} 的关联资料，我想接榜解答。`,
          )
        }
        onAttachContext={
          hostCaps.canUpdateModelContext
            ? (label, text) => void attachModelContext(label, text)
            : undefined
        }
      />
    );
  }

  if (activeMode === "pdf" && pdfData) {
    return (
      <div className="min-h-screen bg-background p-2.5 sm:p-4">
        <div className="mx-auto w-full max-w-5xl space-y-2.5">
          {statusError && (
            <div className="rounded-lg bg-destructive/10 px-3 py-2 text-xs text-destructive">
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
      <div className="min-h-screen bg-background p-2.5 sm:p-4">
        <div className="mx-auto w-full max-w-5xl space-y-2.5">
          {statusError && (
            <div className="rounded-lg bg-destructive/10 px-3 py-2 text-xs text-destructive">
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
    <div className="min-h-screen bg-background p-2.5 text-foreground sm:p-4">
      <div className="mx-auto w-full max-w-6xl space-y-3">
        {standalone && (
          <div className="flex justify-end px-1">
            <Button
              variant="ghost"
              size="icon-xs"
              aria-label="Toggle theme"
              onClick={() => setIsDark((v) => !v)}
            >
              {isDark ? <Sun className="size-3.5" /> : <Moon className="size-3.5" />}
            </Button>
          </div>
        )}

        {statusError && (
          <div className="rounded-lg bg-destructive/10 px-3 py-2 text-xs text-destructive">
            {statusError}
          </div>
        )}

        {statusNotice && (
          <div className="rounded-lg bg-card/85 px-3 py-1.5 text-xs text-foreground shadow-xs">
            {statusNotice}
          </div>
        )}

        <KnowledgeGraphCard
          graph={activeData.graph}
          memberMap={memberMap}
          filterMemberId={filterMemberId}
          hoveredMemberId={hoveredMemberId}
          activeDate={hoveredDate || selectedDate || null}
          selectedNodeId={selectedNodeId}
          isDark={isDark}
          compact={!isWide}
          canAttachContext={hostCaps.canUpdateModelContext}
          onSelectNode={setSelectedNodeId}
          onInspect={handleInspectPath}
          onOpenGapBounty={handleOpenGapModal}
          onAttachContext={(label, text) => void attachModelContext(label, text)}
          onEnterExplore={(slug) => {
            setExploreFocusSlug(slug);
            setActiveMode("explore");
          }}
        />

        {gapModalSlug && (
          <div className="space-y-2 rounded-xl bg-card/85 p-3 shadow-xs">
            <div className="flex items-center justify-between gap-2">
              <span className="text-xs font-semibold">
                从缺口 <span className="font-mono">{gapModalSlug}</span> 发起悬赏
              </span>
              <button
                type="button"
                aria-label="关闭"
                onClick={() => setGapModalSlug(null)}
                className="cursor-pointer rounded p-0.5 text-muted-foreground hover:text-foreground"
              >
                <X className="size-3.5" />
              </button>
            </div>
            <input
              type="text"
              value={gapTitle}
              onChange={(e) => setGapTitle(e.target.value)}
              placeholder="悬赏问题描述"
              className="w-full rounded-lg bg-muted/60 px-2.5 py-1.5 text-xs outline-none focus:ring-1 focus:ring-ring"
            />
            <div className="flex items-center gap-2">
              <input
                type="text"
                value={gapCitation}
                onChange={(e) => setGapCitation(e.target.value)}
                placeholder="可选参考出处（如 《Griffiths 4e》§3.1）"
                className="min-w-0 flex-1 rounded-lg bg-muted/60 px-2.5 py-1.5 text-xs outline-none focus:ring-1 focus:ring-ring"
              />
              <Button
                variant="default"
                size="xs"
                disabled={gapSubmitting || !gapTitle.trim()}
                className="h-7 px-3 text-xs"
                onClick={() => void handleSubmitGapBounty()}
              >
                {gapSubmitting ? "提交中…" : "发布悬赏"}
              </Button>
            </div>
          </div>
        )}

        <HeatmapCard
          members={activeData.members || []}
          memberMap={memberMap}
          heatmap={heatmap}
          activities={activeData.activities || []}
          filterMemberId={filterMemberId}
          hoveredMemberId={hoveredMemberId}
          selectedDate={effectiveDate}
          hoveredDate={hoveredDate}
          isDark={isDark}
          compact={!isWide}
          onFilterMember={setFilterMemberId}
          onHoverMember={setHoveredMemberId}
          onSelectDate={setSelectedDate}
          onHoverDate={setHoveredDate}
          onInspect={handleInspectPath}
        />

        <div
          className={cn(
            isWide ? "grid items-start gap-3 lg:grid-cols-12" : "space-y-3",
          )}
        >
          <div className={cn(isWide && "lg:col-span-7")}>
            <BountiesCard
              bounties={activeData.bounties || []}
              memberMap={memberMap}
              filterMemberId={filterMemberId}
              hoveredMemberId={hoveredMemberId}
              activeBountyId={activeBountyId}
              isDark={isDark}
              compact={!isWide}
              onSelectBounty={(bid) => {
                const nextActive = activeBountyId === bid ? null : bid;
                setActiveBountyId(nextActive);
                if (!nextActive) {
                  setSelectedNodeId(null);
                  return;
                }
                const bounty = (activeData.bounties || []).find((b) => b.id === bid);
                if (!bounty) return;
                const bSec = bounty.citation?.match(/§\s*(\d+(?:\.\d+)?)/)?.[1];
                const bText = `${bounty.title} ${bounty.citation}`.toLowerCase();
                const match = (activeData.graph?.nodes || []).find((n) => {
                  if (n.kind !== "concept" && n.kind !== "gap") return false;
                  const slug = (n.slug ?? "").toLowerCase();
                  const slugSpaced = slug.replace(/-/g, " ");
                  if (slug && (bText.includes(slug) || bText.includes(slugSpaced))) return true;
                  if (bSec && n.citation && n.citation.includes(`§${bSec}`)) return true;
                  return false;
                });
                setSelectedNodeId(match ? match.id : null);
              }}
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

        {/* Borderless bottom receipt + CoLib brand footer */}
        <footer className="flex items-center justify-between gap-2 rounded-xl bg-card/45 px-3 py-2 text-[11px]">
          <div className="flex min-w-0 flex-1 items-center gap-1.5">
            {activeData.latest_receipt ? (
              <>
                <Badge
                  variant="secondary"
                  className="shrink-0 px-1.5 py-0 font-mono text-[10px]"
                >
                  {activeData.latest_receipt.commit_hash}
                </Badge>
                <span className="truncate text-muted-foreground">
                  {activeData.latest_receipt.reverted ? "已回滚 · " : ""}
                  {activeData.latest_receipt.text}
                </span>
                {!activeData.latest_receipt.reverted && (
                  <Button
                    variant="ghost"
                    size="xs"
                    className="h-5 shrink-0 gap-1 px-1.5 text-[10px] text-destructive hover:text-destructive"
                    onClick={() =>
                      void handleDirectRevert(
                        activeData.latest_receipt!.commit_hash,
                      )
                    }
                  >
                    <RotateCcw className="size-2.5" />
                    回滚
                  </Button>
                )}
              </>
            ) : (
              <span className="text-muted-foreground/80">回执：暂无</span>
            )}
          </div>
          <span className="shrink-0 text-xs font-semibold tracking-tight text-muted-foreground/85 select-none">
            CoLib
          </span>
        </footer>
      </div>
    </div>
  );
}
