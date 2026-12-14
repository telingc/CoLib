import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { BookOpen, Flame, Moon, RotateCcw, Sun, Users } from "lucide-react";
import { HeatmapGrid } from "@/components/HeatmapGrid";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { Progress } from "@/components/ui/progress";
import { Separator } from "@/components/ui/separator";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { FALLBACK_DASHBOARD } from "@/lib/sampleData";
import {
  countDistinctMembers,
  type DashboardData,
  type DashboardMember,
} from "@/lib/types";
import { cn } from "@/lib/utils";

export function PanelApp() {
  const [data, setData] = useState<DashboardData | null>(null);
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
        hasLiveDataRef.current = true;
        setData(msg.result.structuredContent as DashboardData);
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
        hasLiveDataRef.current = true;
        setData(msg.params.structuredContent as DashboardData);
      }
    };

    window.addEventListener("message", onMessage);
    initReqIdRef.current = sendHost("ui/initialize", {
      appInfo: { name: "CoLib", version: "0.3.0" },
      appCapabilities: {},
      protocolVersion: "2025-03-26",
    });

    const fallbackTimer = setTimeout(() => {
      if (!hasLiveDataRef.current && window.parent === window) {
        setData(FALLBACK_DASHBOARD);
      }
    }, 300);

    return () => {
      window.removeEventListener("message", onMessage);
      clearTimeout(fallbackTimer);
    };
  }, [sendHost, sendNotify]);

  const activeData = data ?? FALLBACK_DASHBOARD;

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

  const selectedDay = useMemo(
    () => heatmap.find((d) => d.date === effectiveDate),
    [heatmap, effectiveDate],
  );

  const openBounties = useMemo(
    () =>
      (activeData.bounties || [])
        .filter((b) => b.status === "open")
        .slice(0, 4),
    [activeData.bounties],
  );

  const books = useMemo(() => activeData.books || [], [activeData.books]);

  const sendUserAction = (text: string) => {
    sendHost("ui/message", {
      role: "user",
      content: [{ type: "text", text }],
    });
  };

  return (
    <div className="min-h-screen bg-muted/40 p-2">
      <Card className="mx-auto w-full max-w-[380px] gap-0 overflow-hidden py-0 shadow-xs">
        {/* Header */}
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

        <Separator />

        {/* Member filter pills + 14-week Heatmap */}
        <div className="space-y-2.5 px-3.5 py-3">
          <div className="flex flex-wrap gap-1.5">
            <button
              type="button"
              onClick={() => setFilterMemberId(null)}
              className={cn(
                "inline-flex cursor-pointer items-center gap-1 rounded-full border px-2.5 py-0.5 text-[11px] font-medium transition-colors",
                filterMemberId === null
                  ? "border-primary bg-primary text-primary-foreground"
                  : "border-border bg-secondary/70 text-secondary-foreground hover:bg-secondary",
              )}
            >
              全部
            </button>
            {(activeData.members || []).map((m) => {
              const active = filterMemberId === m.id;
              const col = isDark ? m.dark_color : m.light_color;
              return (
                <button
                  key={m.id}
                  type="button"
                  onClick={() =>
                    setFilterMemberId((cur) => (cur === m.id ? null : m.id))
                  }
                  className={cn(
                    "inline-flex cursor-pointer items-center gap-1.5 rounded-full border px-2.5 py-0.5 text-[11px] font-medium transition-colors",
                    active
                      ? "border-primary bg-primary text-primary-foreground"
                      : "border-border bg-secondary/70 text-secondary-foreground hover:bg-secondary",
                  )}
                >
                  <span
                    className="size-2 shrink-0 rounded-full"
                    style={{ background: col }}
                  />
                  <span>{m.display_name}</span>
                </button>
              );
            })}
          </div>

          <HeatmapGrid
            heatmap={heatmap}
            memberMap={memberMap}
            filterMemberId={filterMemberId}
            selectedDate={effectiveDate}
            isDark={isDark}
            compact
            onSelectDate={setSelectedDate}
          />

          <div className="flex items-center gap-2 truncate rounded-md bg-muted px-2.5 py-1.5 text-[11px]">
            <span className="shrink-0 font-mono font-semibold">
              {effectiveDate.slice(5) || "—"}
            </span>
            <span className="truncate text-muted-foreground">
              {selectedDay && selectedDay.entries.length > 0
                ? selectedDay.entries
                    .map((e) => {
                      const m = memberMap[e.member_id];
                      return `${m ? m.display_name : e.member_id}·${e.summary}`;
                    })
                    .join(" / ")
                : "—"}
            </span>
          </div>
        </div>

        <Separator />

        {/* Bounties / Books Tabs */}
        <div className="px-3.5 py-2.5">
          <Tabs defaultValue="bounties" className="gap-2">
            <TabsList className="grid h-8 w-full grid-cols-2">
              <TabsTrigger value="bounties" className="text-xs">
                悬赏
                <Badge
                  variant="secondary"
                  className="ml-1 h-4 px-1.5 font-mono text-[10px]"
                >
                  {openBounties.length}
                </Badge>
              </TabsTrigger>
              <TabsTrigger value="books" className="text-xs">
                图书馆
                <Badge
                  variant="secondary"
                  className="ml-1 h-4 px-1.5 font-mono text-[10px]"
                >
                  {books.length}
                </Badge>
              </TabsTrigger>
            </TabsList>

            <TabsContent value="bounties" className="space-y-1.5">
              {openBounties.length === 0 ? (
                <div className="py-2 text-center text-xs text-muted-foreground">
                  暂无待解悬赏
                </div>
              ) : (
                openBounties.map((b) => {
                  const am = memberMap[b.author_id];
                  const col = am
                    ? isDark
                      ? am.dark_color
                      : am.light_color
                    : "#888";
                  return (
                    <div
                      key={b.id}
                      className="flex items-center gap-2 rounded-lg border bg-card px-2.5 py-1.5"
                    >
                      <Badge
                        variant="secondary"
                        className="px-1.5 py-0 font-mono text-[10px]"
                      >
                        {b.id}
                      </Badge>
                      <span
                        className="size-2 shrink-0 rounded-full"
                        style={{ background: col }}
                      />
                      <span className="min-w-0 flex-1 truncate text-xs">
                        {b.title}
                      </span>
                      <Button
                        variant="ghost"
                        size="xs"
                        className="h-6 px-2 text-[11px]"
                        onClick={() =>
                          sendUserAction(
                            `请帮我调取悬赏 ${b.id} 的关联资料，我想接榜解答。`,
                          )
                        }
                      >
                        接榜
                      </Button>
                    </div>
                  );
                })
              )}
            </TabsContent>

            <TabsContent value="books" className="space-y-2">
              {books.length === 0 ? (
                <div className="py-2 text-center text-xs text-muted-foreground">
                  暂无馆藏书籍
                </div>
              ) : (
                books.slice(0, 4).map((bk) => {
                  const pct = bk.total_chapters
                    ? Math.round((bk.done_chapters / bk.total_chapters) * 100)
                    : 0;
                  return (
                    <div
                      key={bk.id}
                      className="space-y-1.5 rounded-lg border bg-card px-2.5 py-2"
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span className="flex min-w-0 items-center gap-1.5 text-xs font-medium">
                          <BookOpen className="size-3.5 shrink-0 text-muted-foreground" />
                          <span className="truncate">{bk.title}</span>
                        </span>
                        <span className="shrink-0 font-mono text-[11px] text-muted-foreground tabular-nums">
                          {bk.done_chapters}/{bk.total_chapters}
                        </span>
                      </div>
                      <Progress value={pct} className="h-1.5" />
                      {bk.next_chapter && (
                        <div className="flex justify-end">
                          <Button
                            variant="outline"
                            size="xs"
                            className="h-6 px-2 text-[11px]"
                            onClick={() =>
                              sendUserAction(
                                `请精读入库图书馆书籍 \`${bk.id}\` 的第 ${bk.next_chapter!.num} 章。`,
                              )
                            }
                          >
                            精读 Ch.{bk.next_chapter.num}
                          </Button>
                        </div>
                      )}
                    </div>
                  );
                })
              )}
            </TabsContent>
          </Tabs>
        </div>

        <Separator />

        {/* Receipt Footer */}
        <div className="flex items-center justify-between gap-2 bg-muted/50 px-3.5 py-2 text-[11px]">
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
  );
}
