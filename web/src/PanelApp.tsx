import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  App,
  applyDocumentTheme,
  applyHostStyleVariables,
} from "@modelcontextprotocol/ext-apps";
import { Compass, Flame, Moon, RotateCcw, Sun, X } from "lucide-react";
import { BountiesCard } from "@/components/BountiesCard";
import { BountiesFullView } from "@/components/BountiesFullView";
import { HeatmapCard } from "@/components/HeatmapCard";
import { KnowledgeGraphCard } from "@/components/KnowledgeGraphCard";
import { LibraryCard } from "@/components/LibraryCard";
import { NoteCompareView } from "@/components/NoteCompareView";
import { PdfViewer } from "@/components/PdfViewer";
import { PixelWorldExplore } from "@/components/PixelWorldExplore";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { FALLBACK_DASHBOARD } from "@/lib/sampleData";
import {
  countDistinctMembers,
  type BountyEntry,
  type DashboardData,
  type DashboardGraphNode,
  type DashboardMember,
  type FocusSyncResponse,
  type InspectPayload,
  type PdfPageResponse,
  type PdfViewPayload,
  type RawNoteView,
} from "@/lib/types";
import { cn } from "@/lib/utils";

type PanelMode = "overview" | "global" | "explore" | "note" | "bounties" | "pdf";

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

function findMatchingWikiNodeId(
  bounty: BountyEntry | undefined,
  nodes?: DashboardGraphNode[],
): string | null {
  if (!bounty || !Array.isArray(nodes)) return null;
  const bSec = bounty.citation?.match(/§\s*(\d+(?:\.\d+)?)/)?.[1];
  const bText = `${bounty.title} ${bounty.citation}`.toLowerCase();
  const match = nodes.find((n) => {
    if (n.kind !== "concept" && n.kind !== "gap") return false;
    const slug = (n.slug ?? "").toLowerCase();
    const slugSpaced = slug.replace(/-/g, " ");
    if (slug && (bText.includes(slug) || bText.includes(slugSpaced))) return true;
    if (bSec && n.citation && n.citation.includes(`§${bSec}`)) return true;
    return false;
  });
  return match ? match.id : null;
}

export function PanelApp() {
  const [activeMode, setActiveMode] = useState<PanelMode>("overview");
  const [dashData, setDashData] = useState<DashboardData | null>(null);
  const [noteData, setNoteData] = useState<InspectPayload | null>(null);
  const [pdfData, setPdfData] = useState<PdfViewPayload | null>(null);
  const [globalInlineNote, setGlobalInlineNote] = useState<InspectPayload | null>(null);
  const [globalInlinePdf, setGlobalInlinePdf] = useState<PdfViewPayload | null>(null);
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
  const homeModeRef = useRef<"overview" | "global">("overview");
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

  const syncFocusRevNow = useCallback(async () => {
    const app = appRef.current;
    if (!app) return;
    try {
      const res = await app.callServerTool({
        name: "app_focus",
        arguments: {},
      });
      if (res.structuredContent) {
        const sc = res.structuredContent as unknown as FocusSyncResponse;
        if (typeof sc.rev === "number") {
          lastSyncedRevRef.current = sc.rev;
        }
      }
    } catch {
      // Ignore transient focus sync error
    }
  }, []);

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
      } else if (dd.mode === "global") {
        homeModeRef.current = "global";
        setExploreFocusSlug(dd.focus_slug);
        setActiveMode("global");
      } else {
        homeModeRef.current = "overview";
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

    const app = new App({ name: "CoLib", version: "0.3.1" }, {});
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

        void syncFocusRevNow();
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
  }, [applyStructuredContent, syncFocusRevNow]);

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

  // Follow chat `read`/`commit` ONLY when sitting on the companion `overview` sidebar
  useEffect(() => {
    if (window.parent === window) return;
    if (activeMode !== "overview") return;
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
              void callDashboard({
                view: "note",
                target: sc.focus.target,
                update_focus: false,
              });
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

  const openExternalUrl = useCallback(
    async (url: string) => {
      const app = appRef.current;
      if (app && hostCaps.canOpenLink) {
        try {
          const res = await app.openLink({ url });
          if (!res.isError) return;
        } catch {
          // Fallback below
        }
      }
      window.open(url, "_blank", "noopener,noreferrer");
    },
    [hostCaps.canOpenLink],
  );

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

  const handleSubmitBountyDirect = useCallback(
    async (gapSlug: string | undefined, title: string, citation?: string) => {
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
          gap_slug: gapSlug || undefined,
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
        arguments: { view: "note", path, update_focus: false },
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
      await handleSubmitBountyDirect(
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
  }, [gapModalSlug, gapTitle, gapCitation, handleSubmitBountyDirect]);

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
    async (path: string) => {
      if (activeMode === "global") {
        try {
          const payload = await loadNoteForDrawer(path);
          setGlobalInlinePdf(null);
          setGlobalInlineNote(payload);
        } catch (e) {
          setStatusError(e instanceof Error ? e.message : String(e));
        }
        return;
      }
      await callDashboard({ view: "note", path, update_focus: false });
      void syncFocusRevNow();
    },
    [activeMode, loadNoteForDrawer, callDashboard, syncFocusRevNow],
  );

  const handleOpenPdf = useCallback(
    async (bookSlug: string, page?: number) => {
      if (activeMode === "global") {
        try {
          const payload = await loadPdfForDrawer(bookSlug, page);
          setGlobalInlineNote(null);
          setGlobalInlinePdf(payload);
        } catch (e) {
          setStatusError(e instanceof Error ? e.message : String(e));
        }
        return;
      }
      const args: Record<string, unknown> = {
        view: "pdf",
        book_slug: bookSlug,
      };
      if (page && page >= 1) args.page = page;
      void callDashboard(args);
    },
    [activeMode, loadPdfForDrawer, callDashboard],
  );

  const handleBackToHome = useCallback(() => {
    void syncFocusRevNow();
    const targetHome = homeModeRef.current;
    setActiveMode(targetHome);
    if (!dashData) {
      void callDashboard({ view: "overview" });
    }
  }, [dashData, callDashboard, syncFocusRevNow]);

  if (activeMode === "explore") {
    return (
      <PixelWorldExplore
        data={activeData}
        memberMap={memberMap}
        isDark={isDark}
        focusSlug={exploreFocusSlug}
        onExitExplore={handleBackToHome}
        onLoadNote={appRef.current ? loadNoteForDrawer : undefined}
        onFetchRaw={appRef.current ? fetchRawNote : undefined}
        onLoadPdf={appRef.current ? loadPdfForDrawer : undefined}
        onFetchPdfPage={appRef.current ? fetchPdfPage : undefined}
        onDownloadBook={(bookId) =>
          void sendUserAction(
            `请用 CoLib 下载脚本把书籍 \`${bookId}\` 下载到我本地。`,
          )
        }
        onOpenGapBounty={(gapSlug, title, citation) =>
          handleSubmitBountyDirect(gapSlug, title, citation)
        }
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

  if (activeMode === "bounties") {
    return (
      <BountiesFullView
        bounties={activeData.bounties || []}
        members={activeData.members || []}
        memberMap={memberMap}
        isDark={isDark}
        canAttachContext={hostCaps.canUpdateModelContext}
        onBack={handleBackToHome}
        onClaim={(bid) =>
          void sendUserAction(
            `请帮我调取悬赏 ${bid} 的关联资料，我想接榜解答。`,
          )
        }
        onOpenBounty={(title, citation) =>
          handleSubmitBountyDirect(undefined, title, citation)
        }
        onAttachContext={(label, text) => void attachModelContext(label, text)}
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
            onBack={handleBackToHome}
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
            onBack={handleBackToHome}
            onSelectRelated={(p) => void handleInspectPath(p)}
            onOpenPdf={(slug, pg) => void handleOpenPdf(slug, pg)}
            onFetchRaw={fetchRawNote}
            onOpenExternal={(u) => void openExternalUrl(u)}
          />
        </div>
      </div>
    );
  }

  const FooterBar = (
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
  );

  // Full-Canvas Global Showcase Workspace (triggered from left sidebar plugin entry)
  if (activeMode === "global") {
    return (
      <div className="min-h-screen bg-background p-4 text-foreground sm:p-6">
        <div className="mx-auto w-full max-w-7xl space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-2 px-1">
            <div className="flex items-center gap-2.5">
              <Badge variant="secondary" className="gap-1.5 px-2.5 py-1 text-xs">
                <Flame className="size-3.5" />
                <span>今日 {todayCount} 人在学 · 连学 {activeData.streak || 0} 天</span>
              </Badge>
            </div>
            <div className="flex items-center gap-1.5">
              <Button
                variant="secondary"
                size="xs"
                className="h-7 gap-1.5 px-2.5 text-xs"
                onClick={() => setActiveMode("explore")}
              >
                <Compass className="size-3.5" />
                像素探索大陆
              </Button>
              {standalone && (
                <Button
                  variant="ghost"
                  size="icon-xs"
                  aria-label="Toggle theme"
                  onClick={() => setIsDark((v) => !v)}
                >
                  {isDark ? <Sun className="size-3.5" /> : <Moon className="size-3.5" />}
                </Button>
              )}
            </div>
          </div>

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

          <div className="grid items-start gap-4 lg:grid-cols-12">
            {/* Left Canvas: Wiki 3-Column Graph + Locked Heatmap */}
            <div className="space-y-4 lg:col-span-7">
              <KnowledgeGraphCard
                graph={activeData.graph}
                memberMap={memberMap}
                filterMemberId={filterMemberId}
                hoveredMemberId={hoveredMemberId}
                activeDate={hoveredDate || selectedDate || null}
                selectedNodeId={selectedNodeId}
                isDark={isDark}
                compact={false}
                canAttachContext={hostCaps.canUpdateModelContext}
                onSelectNode={setSelectedNodeId}
                onInspect={(p) => void handleInspectPath(p)}
                onOpenGapBounty={handleOpenGapModal}
                onAttachContext={(label, text) => void attachModelContext(label, text)}
                onEnterExplore={(slug) => {
                  setExploreFocusSlug(slug);
                  setActiveMode("explore");
                }}
              />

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
                compact={false}
                onFilterMember={setFilterMemberId}
                onHoverMember={setHoveredMemberId}
                onSelectDate={setSelectedDate}
                onHoverDate={setHoveredDate}
                onInspect={(p) => void handleInspectPath(p)}
              />
            </div>

            {/* Right Workspace: Inline Note/PDF Reader OR 3+1 Bounties + Library */}
            <div className="space-y-4 lg:col-span-5">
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

              {globalInlineNote ? (
                <NoteCompareView
                  payload={globalInlineNote}
                  isDark={isDark}
                  canGoBack
                  onBack={() => setGlobalInlineNote(null)}
                  onSelectRelated={(p) => void handleInspectPath(p)}
                  onOpenPdf={(slug, pg) => void handleOpenPdf(slug, pg)}
                  onFetchRaw={fetchRawNote}
                  onOpenExternal={(u) => void openExternalUrl(u)}
                />
              ) : globalInlinePdf ? (
                <PdfViewer
                  payload={globalInlinePdf}
                  fetchPage={fetchPdfPage}
                  canGoBack
                  onBack={() => setGlobalInlinePdf(null)}
                  onDownloadBook={(bookId) =>
                    void sendUserAction(
                      `请用 CoLib 下载脚本把书籍 \`${bookId}\` 下载到我本地。`,
                    )
                  }
                />
              ) : (
                <>
                  <BountiesCard
                    bounties={activeData.bounties || []}
                    memberMap={memberMap}
                    filterMemberId={filterMemberId}
                    hoveredMemberId={hoveredMemberId}
                    activeBountyId={activeBountyId}
                    isDark={isDark}
                    compact={false}
                    onSelectBounty={(bid) => {
                      const nextActive = activeBountyId === bid ? null : bid;
                      setActiveBountyId(nextActive);
                      const bounty = (activeData.bounties || []).find((b) => b.id === bid);
                      setSelectedNodeId(
                        nextActive
                          ? findMatchingWikiNodeId(bounty, activeData.graph?.nodes)
                          : null,
                      );
                    }}
                    onClaim={(bid) =>
                      void sendUserAction(
                        `请帮我调取悬赏 ${bid} 的关联资料，我想接榜解答。`,
                      )
                    }
                    onOpenAllBounties={() => setActiveMode("bounties")}
                  />

                  <LibraryCard
                    books={activeData.books || []}
                    memberMap={memberMap}
                    isDark={isDark}
                    compact={false}
                    onOpenBook={(bookId) => void handleOpenPdf(bookId)}
                    onDownloadBook={(bookId) =>
                      void sendUserAction(
                        `请用 CoLib 下载脚本把书籍 \`${bookId}\` 下载到我本地。`,
                      )
                    }
                  />
                </>
              )}
            </div>
          </div>

          {FooterBar}
        </div>
      </div>
    );
  }

  return (
    <div className="min-h-screen bg-background p-2.5 text-foreground sm:p-4">
      <div className="mx-auto w-full max-w-6xl space-y-3">
        {standalone && (
          <div className="flex justify-end gap-1 px-1">
            <Button
              variant="ghost"
              size="xs"
              className="h-7 gap-1 px-2 text-xs"
              onClick={() => {
                homeModeRef.current = "global";
                setActiveMode("global");
              }}
            >
              全屏展台
            </Button>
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
          onInspect={(p) => void handleInspectPath(p)}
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
          onInspect={(p) => void handleInspectPath(p)}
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
                const bounty = (activeData.bounties || []).find((b) => b.id === bid);
                setSelectedNodeId(
                  nextActive
                    ? findMatchingWikiNodeId(bounty, activeData.graph?.nodes)
                    : null,
                );
              }}
              onClaim={(bid) =>
                void sendUserAction(
                  `请帮我调取悬赏 ${bid} 的关联资料，我想接榜解答。`,
                )
              }
              onOpenAllBounties={() => setActiveMode("bounties")}
            />
          </div>

          <div className={cn(isWide && "lg:col-span-5")}>
            <LibraryCard
              books={activeData.books || []}
              memberMap={memberMap}
              isDark={isDark}
              compact={!isWide}
              onOpenBook={(bookId) => void handleOpenPdf(bookId)}
              onDownloadBook={(bookId) =>
                void sendUserAction(
                  `请用 CoLib 下载脚本把书籍 \`${bookId}\` 下载到我本地。`,
                )
              }
            />
          </div>
        </div>

        {FooterBar}
      </div>
    </div>
  );
}
