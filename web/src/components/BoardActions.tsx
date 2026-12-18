import { useState } from "react";
import { NotebookText, Bell, CheckCheck, RefreshCw, WifiOff } from "lucide-react";
import { Popover } from "radix-ui";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import type { BoardSync, Notice } from "./useBoardSync";

const verbs = {
  submit: "提交了方案",
  request_changes: "希望你补充方案",
  accept: "采纳了你的方案",
  claim: "接下了你的悬赏",
  archive: "归档了你的悬赏",
  wiki: "更新了共同笔记",
  edit: "更新了你参与的题面",
};

function EarlierNotices({ load }: { load: BoardSync["loadEarlier"] }) {
  const [state, setState] = useState<"idle" | "loading" | "error">("idle");
  return (
    <Button
      size="xs"
      variant="ghost"
      className="mt-1 w-full text-muted-foreground"
      disabled={state === "loading"}
      onClick={async () => {
        setState("loading");
        try {
          await load();
          setState("idle");
        } catch {
          setState("error");
        }
      }}
    >
      {state === "loading"
        ? "正在加载…"
        : state === "error"
          ? "加载失败，点击重试"
          : "查看更多通知"}
    </Button>
  );
}

export function BoardActions({
  sync,
  open,
  notebook,
}: {
  sync: BoardSync;
  open: (notice: Notice) => void;
  notebook: () => void;
}) {
  const { inbox, busy, offline, refresh, mark } = sync;
  const label = offline ? "同步中断，点击重试" : busy ? "正在刷新看板" : "刷新看板";
  const bell = inbox.unread ? "我的通知，" + inbox.unread + " 条未读" : "我的通知";
  return (
    <>
      <Button
        size="icon-xs"
        variant="ghost"
        aria-label={label}
        title={label}
        disabled={busy}
        onClick={refresh}
        className={offline ? "text-destructive" : "text-muted-foreground"}
      >
        {offline && !busy ? (
          <WifiOff />
        ) : (
          <RefreshCw className={cn(busy && "motion-safe:animate-spin")} />
        )}
      </Button>
      <Button
        size="icon-xs"
        variant="ghost"
        className="relative text-muted-foreground"
        title={sync.notebook?.pending ? "我的笔记 · 有待确认内容" : "我的笔记"}
        aria-label="我的笔记"
        onClick={notebook}
      >
        <NotebookText />
        {!!sync.notebook?.pending && (
          <span
            aria-hidden
            className="absolute top-0.5 right-0.5 size-1.5 rounded-full bg-[var(--color-text-info,#5884cd)] ring-2 ring-background"
          />
        )}
      </Button>
      <Popover.Root>
        <Popover.Trigger asChild>
          <Button
            size="icon-xs"
            variant="ghost"
            className="relative text-muted-foreground"
            title={bell}
            aria-label={bell}
          >
            <Bell />
            {inbox.unread > 0 && (
              <span
                aria-hidden
                className="absolute top-0.5 right-0.5 size-1.5 rounded-full bg-[var(--color-text-info,#5884cd)] ring-2 ring-background"
              />
            )}
          </Button>
        </Popover.Trigger>
        <Popover.Portal>
          <Popover.Content
            align="end"
            collisionPadding={10}
            sideOffset={6}
            aria-label="我的通知"
            className="z-50 w-[min(21rem,calc(100vw-1.5rem))] rounded-xl border bg-popover p-2 text-popover-foreground shadow-lg"
          >
            <header className="flex items-center justify-between px-2 py-1.5">
              <h3 className="text-sm font-semibold">我的通知</h3>
              {inbox.unread > 0 && inbox.items.length > 0 && (
                <Button
                  size="xs"
                  variant="ghost"
                  onClick={() => void mark(Math.max(...inbox.items.map((n) => n.id)), true)}
                >
                  <CheckCheck /> 全部已读
                </Button>
              )}
            </header>
            {inbox.items.length === 0 ? (
              <p className="p-5 text-center text-xs text-muted-foreground">
                {offline ? "等待重新连接" : "暂时没有新消息"}
              </p>
            ) : (
              <div className="max-h-[min(56vh,22rem)] overflow-y-auto overscroll-contain">
                {inbox.items.map((n) => (
                  <Popover.Close asChild key={n.id}>
                    <button
                      type="button"
                      className="flex w-full items-start gap-2 rounded-lg px-2 py-2.5 text-left hover:bg-accent focus-visible:bg-accent"
                      onClick={() => {
                        if (!n.seen) void mark(n.id);
                        open(n);
                      }}
                    >
                      <span
                        className={cn(
                          "mt-1.5 size-1.5 shrink-0 rounded-full",
                          !n.seen && "bg-[var(--color-text-info,#5884cd)]",
                        )}
                      />
                      <span className="min-w-0 flex-1 space-y-1">
                        <span className="flex items-baseline justify-between gap-2 text-xs text-muted-foreground">
                          <span>
                            @{n.actor_id} {verbs[n.kind]}
                          </span>
                          <time dateTime={n.created_at}>
                            {new Date(n.created_at).toLocaleDateString("zh-CN", {
                              month: "numeric",
                              day: "numeric",
                            })}
                          </time>
                        </span>
                        <span
                          className={cn(
                            "line-clamp-2 break-all text-[13px]",
                            !n.seen && "font-medium",
                          )}
                        >
                          {n.title}
                        </span>
                      </span>
                    </button>
                  </Popover.Close>
                ))}
                {inbox.next && <EarlierNotices key={inbox.next} load={sync.loadEarlier} />}
              </div>
            )}
          </Popover.Content>
        </Popover.Portal>
      </Popover.Root>
    </>
  );
}
