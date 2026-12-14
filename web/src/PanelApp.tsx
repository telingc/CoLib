import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Flame, Moon, RotateCcw, Sun, Users } from "lucide-react";
import { BountiesCard } from "@/components/BountiesCard";
import { HeatmapCard } from "@/components/HeatmapCard";
import { KnowledgeGraphCard } from "@/components/KnowledgeGraphCard";
import { LibraryCard } from "@/components/LibraryCard";
import { NoteCompareView } from "@/components/NoteCompareView";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { FALLBACK_DASHBOARD } from "@/lib/sampleData";
import {
  countDistinctMembers,
  type DashboardData,
  type DashboardMember,
  type InspectPayload,
} from "@/lib/types";

function isInspectPayload(sc: unknown): sc is InspectPayload {
  return (
    Boolean(sc) &&
    typeof sc === "object" &&
    (sc as { mode?: unknown }).mode === "inspect"
  );
}

export function PanelApp() {
  const [dashData, setDashData] = useState<DashboardData | null>(null);
  const [inspectData, setInspectData] = useState<InspectPayload | null>(null);
  const [isDark, setIsDark] = useState(false);
  const [filterMemberId, setFilterMemberId] = useState<string | null>(null);
  const [selectedDate, setSelectedDate] = useState<string>("");

  const rpcSeqRef = useRef(1);
  const initReqIdRef = useRef<number | null>(null);
  const hostReadyRef = useRef(false);
  const hasLiveDataRef = useRef(false);

  const sendHost = useCallback(
    (method: string, params: Record<string, unknown> = {}) => {
      const id = rpcSeqRef.current++;
      try {
        window.parent.postMessage(
          { jsonrpc: "2.0", id, method, params },
          "*",
        );
      } catch {
        // Standalone preview outside MCP iframe host
      }
      return id;
    },
    [],
  );

  const sendNotify = useCallback(
    (method: string, params: Record<string, unknown> = {}) => {
      try {
        window.parent.postMessage({ jsonrpc: "2.0", method, params }, "*");
      } catch {
        // Ignore standalone preview errors
      }
    },
    [],
  );

  useEffect(() => {
    document.documentElement.classList.toggle("dark", isDark);
  }, [isDark]);

  const applyStructuredContent = useCallback((sc: unknown) => {
    if (!sc || typeof sc !== "object") return;
    hasLiveDataRef.current = true;
    if (isInspectPayload(sc)) {
      setInspectData(sc);
    } else {
      setInspectData(null);
      setDashData(sc as DashboardData);
    }
  }, []);

  useEffect(() => {
    const onMessage = (ev: MessageEvent) => {
      const msg = ev.data;
      if (!msg || typeof msg !== "object") return;

      if (
        initReqIdRef.current !== null &&
        msg.id === initReqIdRef.current &&
        msg.result &&
        !hostReadyRef.current
      ) {
        hostReadyRef.current = true;
        const theme = msg.result?.hostContext?.theme;
        if (theme === "dark" || theme === "light") {
          setIsDark(theme === "dark");
        }
        sendNotify("ui/notifications/initialized", {});
        setTimeout(() => {
          if (!hasLiveDataRef.current) {
            sendHost("tools/call", { name: "dashboard", arguments: {} });
          }
        }, 250);
      }

      if (msg.result?.structuredContent) {
        applyStructuredContent(msg.result.structuredContent);
      }
      if (
        msg.method === "ui/notifications/host-context-changed" &&
        msg.params?.theme
      ) {
        setIsDark(msg.params.theme === "dark");
      }
      if (
        msg.method === "ui/notifications/tool-result" &&
        msg.params?.structuredContent
      ) {
        applyStructuredContent(msg.params.structuredContent);
      }
    };

    window.addEventListener("message", onMessage);
    initReqIdRef.current = sendHost("ui/initialize", {
      appInfo: { name: "CoLib", version: "0.4.0" },
      appCapabilities: {},
      protocolVersion: "2025-03-26",
    });

    const fallbackTimer = setTimeout(() => {
      if (!hasLiveDataRef.current && window.parent === window) {
        setDashData(FALLBACK_DASHBOARD);
      }
    }, 300);

    return () => {
      window.removeEventListener("message", onMessage);
      clearTimeout(fallbackTimer);
    };
  }, [applyStructuredContent, sendHost, sendNotify]);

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

  const sendUserAction = (text: string) => {
    sendHost("ui/message", {
      role: "user",
      content: [{ type: "text", text }],
    });
  };

  const handleInspectPath = (path: string) => {
    sendHost("tools/call", {
      name: "inspect",
      arguments: { path },
    });
  };

  const handleBackToDashboard = () => {
    setInspectData(null);
    if (!dashData) {
      sendHost("tools/call", { name: "dashboard", arguments: {} });
    }
  };

  if (inspectData) {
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
          <NoteCompareView
            payload={inspectData}
            isDark={isDark}
            canGoBack
            onBack={handleBackToDashboard}
            onSelectRelated={handleInspectPath}
          />
        </div>
      </div>
    );
  }

  return (
    <div className="min-h-screen bg-muted/40 p-2">
      <div className="mx-auto w-full max-w-[380px] space-y-2.5">
        {/* Compact Header */}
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

        {/* 1. Knowledge Graph Card (Top) */}
        <KnowledgeGraphCard
          graph={activeData.graph}
          memberMap={memberMap}
          filterMemberId={filterMemberId}
          isDark={isDark}
          compact
          onInspect={handleInspectPath}
          onAction={sendUserAction}
        />

        {/* 2. Standalone Heatmap Card */}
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

        {/* 3. Standalone Bounties Card */}
        <BountiesCard
          bounties={activeData.bounties || []}
          memberMap={memberMap}
          isDark={isDark}
          compact
          onClaim={(bid) =>
            sendUserAction(
              `请帮我调取悬赏 ${bid} 的关联资料，我想接榜解答。`,
            )
          }
        />

        {/* 4. Standalone Library Card */}
        <LibraryCard
          books={activeData.books || []}
          memberMap={memberMap}
          isDark={isDark}
          compact
          onIngestChapter={(bookId, chNum) =>
            sendUserAction(
              `请精读入库图书馆书籍 \`${bookId}\` 的第 ${chNum} 章。`,
            )
          }
        />

        {/* 5. Receipt Footer */}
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
                      sendUserAction(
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
