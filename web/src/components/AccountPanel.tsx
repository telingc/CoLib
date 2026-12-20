import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { App } from "@modelcontextprotocol/ext-apps";
import {
  ArrowLeft,
  ArrowRight,
  BookOpen,
  Check,
  ChevronRight,
  CircleUserRound,
  Clock3,
  History,
  NotebookPen,
  Laptop,
  Monitor,
  Pencil,
  Plus,
  RefreshCw,
  ShieldCheck,
  Trash2,
  X,
} from "lucide-react";
import { Button } from "./ui/button";
import { Badge } from "./ui/badge";
import { FieldAction } from "./FieldAction";
import { OnlineTime, type OnlineStats } from "./OnlineTime";
import type { BoardSync } from "./useBoardSync";

import { version as release } from "../../package.json";
const highlights = [
  [BookOpen, "一个看板就够了", "初始化后，在看板的「我的笔记」里选稿。选完可以直接返回看板。"],
  [
    NotebookPen,
    "放心返回，随时续写",
    "上传时点左上角返回。看到「已暂存」后，7 天内可以在本机继续输入。",
  ],
  [History, "回顾每次更新", "点下方的「往期版本」查看变化。以后也能从「我的设备」打开更新日志。"],
] as const;
const history = [
  ["0.7.5", "有候选笔记时显示「本机」，整理后可直接核对。探索地图的长路共用山口。"],
  ["0.7.4", "合并「我的笔记」。服务器接收批量发布后可以关页，手动输入支持本机恢复。"],
  ["0.7.3", "本机选稿支持滑动、连选和改日期。所有新笔记都要先核对 Wiki。"],
  ["0.7.2", "支持本机选稿、增量初始化和在看板向 Agent 反馈修改意见。"],
  ["0.7.1", "我的笔记支持手动投稿、版本对照、撤回和恢复。"],
  ["0.7.0", "悬赏支持多方案与持续讨论。支持手写稿核对和笔记修订。"],
  ["0.6.9", "支持多设备和 Apple Silicon Mac。悬赏题面可以直接输入，书架保留「更多书籍」。"],
  ["0.6.8", "悬赏支持 Markdown 题面与修订。探索地图复用道路，Windows 新增定时更新。"],
  ["0.6.7", "按笔记原日期投稿，简化工作区初始化，调整雪山地形。"],
  ["0.6.6", "改善侧栏标签恢复、全屏布局和探索模式的地形路线。"],
];
type Device = {
  id: string;
  name: string;
  current: boolean;
  platform?: string;
  client?: string;
  version?: string;
  last_seen?: number;
  created_at: number;
};
type Pending = { platform: string; challenge: string; expires: number };
type Result = {
  online?: OnlineStats;
  devices?: Device[];
  viewer_id?: string;
  request?: Pending;
  seen?: boolean;
};
type View =
  | "devices"
  | "pair"
  | "confirm"
  | "remove"
  | "rename"
  | "news"
  | "history"
  | "time"
  | "clearTime";
const label = (d: Device) =>
  d.name || (d.platform ? d.platform + " 电脑" : d.current ? "这台电脑" : "原有设备");
const field =
  "h-10 w-full rounded-lg border bg-background px-3 text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring/50";
const titles: Record<View, string> = {
  devices: "我的设备",
  pair: "添加设备",
  confirm: "核对新设备",
  remove: "移除设备",
  rename: "重命名设备",
  news: "本次更新",
  history: "更新日志",
  time: "看板在线时长",
  clearTime: "清除时长记录",
};

export function AccountPanel({
  app,
  viewer,
  sync,
  idle,
}: {
  app: App;
  viewer: string;
  sync: BoardSync;
  idle: boolean;
}) {
  const [view, setView] = useState<View>();
  const [devices, setDevices] = useState<Device[]>([]);
  const [online, setOnline] = useState<OnlineStats>();
  const [target, setTarget] = useState<Device>();
  const [value, setValue] = useState("");
  const [request, setRequest] = useState<Pending>();
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const [waiting, setWaiting] = useState(0);
  const [busy, setBusy] = useState(false);
  const dialog = useRef<HTMLDialogElement>(null);
  const [past, setPast] = useState(false);
  const generation = useRef(0);
  const seen = useRef("");
  const status = sync.release;
  const news = status?.version === release && (status.unseen || status.updated);
  const marker = news ? (status?.unseen ? "board:" : "client:") + release : "";
  const call = useCallback(
    async (action: string, extra: Record<string, string> = {}) => {
      const res = await app.callServerTool(
        { name: "app_devices", arguments: { action, ...extra } },
        { timeout: 12000 },
      );
      if (res.isError) {
        const detail = res.content[0];
        throw Error(detail?.type === "text" ? detail.text : "操作未完成，请重试。");
      }
      const data = res._meta as Result | undefined;
      if (!data || (data.viewer_id && data.viewer_id !== viewer))
        throw Error("账号已变化，请重新打开看板。");
      return data;
    },
    [app, viewer],
  );
  const go = useCallback((to?: View) => {
    generation.current++;
    setWaiting(0);
    setPast(false);
    setBusy(false);
    setError("");
    setMessage("");
    setView(to);
    if (to !== "confirm") setRequest(undefined);
    if (to !== "confirm" && to !== "rename") setValue("");
  }, []);
  const acknowledge = () => {
    seen.current = marker;
    void call("seen", { version: release }).catch(() => {
      /* The next session will retry. */
    });
  };
  const close = () => {
    if (view === "news") acknowledge();
    go();
    setDevices([]);
    setOnline(undefined);
    setTarget(undefined);
  };
  async function run(action: string, extra: Record<string, string> = {}, success = "") {
    const seq = ++generation.current;
    setBusy(true);
    setMessage("");
    setError("");
    try {
      const data = await call(action, extra);
      if (seq !== generation.current) return;
      if (action === "inspect" && data.request) {
        setRequest(data.request);
        go("confirm");
        return;
      }
      if (!Array.isArray(data.devices)) throw Error("未能加载设备列表。");
      setDevices(data.devices);
      setOnline(data.online);
      if (action.startsWith("time_") && data.online) {
        sync.trackTime(data.online.enabled);
        go("time");
      } else go("devices");
      setMessage(success);
      if (action === "approve") setWaiting((request?.expires ?? 0) * 1000);
    } catch (e) {
      if (seq === generation.current) setError(e instanceof Error ? e.message : "请刷新后重试。");
    } finally {
      if (seq === generation.current) setBusy(false);
    }
  }
  const list = () => {
    go("devices");
    void run("list");
  };
  useEffect(() => {
    if (!waiting || view !== "devices") return;
    // Approval precedes activation. Check only while the approving member is
    // still watching this window. Never keep a background device poll alive.
    let done = false;
    let timer: number;
    const check = async () => {
      if (done || document.hidden) return;
      if (Date.now() > waiting) {
        setMessage("配对时间已结束，请刷新设备列表确认结果。");
        setWaiting(0);
        return;
      }
      try {
        const { devices: next } = await call("list");
        if (done) return;
        if (next?.some((d) => !devices.some((old) => old.id === d.id))) {
          setDevices(next);
          setMessage("新设备已接入。");
          setWaiting(0);
          return;
        }
      } catch {
        /* A temporary outage does not undo an authorization. */
      }
      if (!done) timer = window.setTimeout(check, 4000);
    };
    const wake = () => {
      window.clearTimeout(timer);
      if (!document.hidden) timer = window.setTimeout(check, 500);
    };
    timer = window.setTimeout(check, 3500);
    document.addEventListener("visibilitychange", wake);
    return () => {
      done = true;
      window.clearTimeout(timer);
      document.removeEventListener("visibilitychange", wake);
    };
  }, [waiting, view, call, devices]);
  useEffect(() => {
    if (!idle || view || !marker || seen.current === marker || sync.offline) return;
    const show = () => {
      if (
        document.hidden ||
        document.querySelector(
          "dialog[open],[role=dialog],[data-colib-draft],[data-radix-popper-content-wrapper],input:focus,textarea:focus,[contenteditable]:focus",
        )
      )
        return;
      if (seen.current !== marker) setView("news");
    };
    const timer = window.setTimeout(show, 950);
    document.addEventListener("visibilitychange", show);
    return () => {
      window.clearTimeout(timer);
      document.removeEventListener("visibilitychange", show);
    };
  }, [idle, view, marker, sync.offline]);
  useEffect(() => {
    if (view === "news" && status && !news) go();
  }, [news, view, status, go]);
  useLayoutEffect(() => {
    const el = dialog.current;
    if (!el || !view) return;
    if (!el.open) el.showModal();
    el.scrollTop = 0;
    (el.querySelector("input") ?? el.querySelector("h2"))?.focus({ preventScroll: true });
  }, [view, past]);
  const isNews = view === "news";
  const updates = isNews || view === "history";
  const code = value.toUpperCase().replace(/[\s-]/g, "");
  const headline = past
    ? "往期版本"
    : isNews
      ? (status?.unseen ? "CoLib 看板已更新至 v" : "本机插件已更新至 v") + release
      : view === "history"
        ? "更新日志 · v" + release
        : view
          ? titles[view]
          : "";
  return (
    <>
      <Button
        size="xs"
        variant="ghost"
        className="gap-1 text-muted-foreground"
        aria-haspopup="dialog"
        aria-label="我的设备"
        title={"@" + viewer + " · 我的设备与更新日志"}
        onClick={list}
      >
        <CircleUserRound />
        <span>我的设备</span>
      </Button>
      {view && (
        <dialog
          ref={dialog}
          className="account-dialog rounded-2xl border bg-popover text-popover-foreground shadow-xl"
          aria-labelledby="account-title"
          onCancel={(e) => {
            e.preventDefault();
            if (past) setPast(false);
            else close();
          }}
          onClick={(e) => {
            if (e.target === e.currentTarget) close();
          }}
        >
          <section
            className={
              updates ? "release-sheet flex flex-col gap-4 p-4 sm:p-5" : "space-y-4 p-4 sm:p-5"
            }
          >
            <header className="flex items-center gap-2">
              {past ? (
                <Button
                  size="icon-xs"
                  variant="ghost"
                  aria-label="返回本次更新"
                  onClick={() => setPast(false)}
                >
                  <ArrowLeft />
                </Button>
              ) : (
                !isNews &&
                view !== "devices" && (
                  <Button size="icon-xs" variant="ghost" aria-label="返回设备列表" onClick={list}>
                    <ArrowLeft />
                  </Button>
                )
              )}
              <h2
                className="flex-1 text-base font-semibold tracking-tight outline-none"
                tabIndex={-1}
                id="account-title"
              >
                {headline}
              </h2>
              <Button size="icon-xs" aria-label="关闭账号窗口" variant="ghost" onClick={close}>
                <X />
              </Button>
            </header>
            {view === "devices" && (
              <>
                <div className="flex items-center justify-between gap-2">
                  <span className="min-w-0 truncate text-sm text-muted-foreground">@{viewer}</span>
                  <Button
                    size="icon-xs"
                    variant="ghost"
                    aria-label="刷新设备列表"
                    title="刷新设备列表"
                    disabled={busy}
                    onClick={list}
                  >
                    <RefreshCw className={busy ? "animate-spin" : ""} />
                  </Button>
                </div>
                <ul className="divide-y rounded-xl border">
                  {devices.map((d) => {
                    const Icon = d.platform === "Windows" ? Monitor : Laptop;
                    const when = d.last_seen
                      ? new Date(d.last_seen * 1000).toLocaleString("zh-CN", {
                          month: "numeric",
                          day: "numeric",
                          hour: "2-digit",
                          minute: "2-digit",
                        })
                      : null;
                    return (
                      <li key={d.id} className="flex items-center gap-2 px-2.5 py-3">
                        <Icon className="size-4 shrink-0 text-muted-foreground" />
                        <section className="min-w-0 flex-1">
                          <div className="flex items-center gap-1.5">
                            <strong className="truncate text-sm font-medium" title={label(d)}>
                              {label(d)}
                            </strong>
                            {d.current && <Badge variant="secondary">本机</Badge>}
                          </div>
                          <p className="mt-1 text-xs leading-relaxed text-muted-foreground">
                            {[
                              d.name && d.platform,
                              d.client,
                              d.version && "v" + d.version,
                              when ? "最近连接 " + when : "等待连接",
                            ]
                              .filter(Boolean)
                              .join(" · ")}
                          </p>
                        </section>
                        <Button
                          size="icon-xs"
                          variant="ghost"
                          title="重命名设备"
                          aria-label={"重命名 " + label(d)}
                          onClick={() => {
                            setTarget(d);
                            setValue(label(d));
                            go("rename");
                          }}
                        >
                          <Pencil />
                        </Button>
                        {!d.current && (
                          <Button
                            size="icon-xs"
                            variant="ghost"
                            title="移除设备"
                            aria-label={"移除 " + label(d)}
                            onClick={() => {
                              setTarget(d);
                              go("remove");
                            }}
                          >
                            <Trash2 />
                          </Button>
                        )}
                      </li>
                    );
                  })}
                  {!devices.length && (
                    <li className="p-4 text-center text-xs text-muted-foreground">
                      {busy ? "正在读取设备…" : "请刷新设备列表"}
                    </li>
                  )}
                </ul>
                {online && (
                  <Button
                    variant="ghost"
                    className="w-full justify-start px-2"
                    onClick={() => go("time")}
                  >
                    <Clock3 /> 看板在线时长
                    <span className="ml-auto text-xs text-muted-foreground">
                      {online.enabled ? "已开启" : online.total ? "已暂停" : "未开启"}
                    </span>
                    <ChevronRight className="text-muted-foreground" />
                  </Button>
                )}
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <Button
                    variant="ghost"
                    size="sm"
                    className="text-muted-foreground"
                    onClick={() => {
                      if (news) acknowledge();
                      go("history");
                    }}
                  >
                    更新日志
                    <ChevronRight />
                  </Button>
                  <Button size="sm" onClick={() => go("pair")}>
                    <Plus />
                    添加设备
                  </Button>
                </div>
              </>
            )}
            {view === "pair" && (
              <FieldAction
                className="space-y-4"
                label="核对设备"
                icon={<ArrowRight />}
                disabled={busy || code.length !== 10}
                onConfirm={() => void run("inspect", { code })}
              >
                <p className="text-sm leading-relaxed">
                  在新电脑打开 CoLib 安装器，选择「已有账号」，再把那台电脑上的配对码填在这里。
                </p>
                <input
                  className={field + " text-center font-mono text-lg tracking-widest uppercase"}
                  aria-label="新设备配对码"
                  value={value}
                  autoComplete="off"
                  spellCheck={false}
                  placeholder="ABCDE 12345"
                  onChange={(e) =>
                    setValue(
                      e.target.value
                        .toUpperCase()
                        .replace(/[^0-9A-F]/g, "")
                        .slice(0, 10)
                        .replace(/^(.{5})(.+)/, "$1 $2"),
                    )
                  }
                />
                <p className="text-xs leading-relaxed text-muted-foreground">
                  配对码 5 分钟内有效。仅输入本人新设备上的号码。
                </p>
              </FieldAction>
            )}
            {view === "confirm" && request && (
              <>
                <div className="rounded-xl bg-muted/60 p-4 text-center">
                  <Laptop className="mx-auto mb-2 size-6" />
                  <strong>{request.platform}</strong>
                  <p className="mt-1 font-mono text-lg tracking-wider">{value}</p>
                </div>
                <p className="text-sm leading-relaxed">
                  确认这是你正在使用的电脑。它将获得 @{viewer} 的全部账号权限，现有设备保持登录。
                </p>
                <Button
                  className="w-full"
                  disabled={busy}
                  onClick={() =>
                    void run(
                      "approve",
                      { code, challenge: request.challenge },
                      "已授权。请回到新电脑确认账号并完成接入。",
                    )
                  }
                >
                  <ShieldCheck />
                  授权这台设备
                </Button>
              </>
            )}
            {view === "rename" && target && (
              <FieldAction
                className="space-y-4"
                label="保存名称"
                disabled={busy || !value.trim()}
                onConfirm={() =>
                  void run("rename", { id: target.id, name: value.trim() }, "已保存设备名称。")
                }
              >
                <input
                  className={field}
                  aria-label="设备名称"
                  value={value}
                  maxLength={32}
                  onChange={(e) => setValue(e.target.value)}
                />
              </FieldAction>
            )}
            {view === "remove" && target && (
              <>
                <p className="text-sm leading-relaxed">
                  移除「{label(target)}
                  」后，这份凭据将立即失效。该电脑上的本地文件和之前的贡献会保留。
                </p>
                <Button
                  className="w-full"
                  variant="destructive"
                  disabled={busy}
                  onClick={() => void run("remove", { id: target.id }, "设备已移除。")}
                >
                  确认移除
                </Button>
              </>
            )}
            {online && (view === "time" || view === "clearTime") && (
              <OnlineTime
                stats={online}
                busy={busy}
                unavailable={sync.counterPaused}
                clear={view === "clearTime"}
                confirmClear={(value) => go(value ? "clearTime" : "time")}
                run={run}
              />
            )}
            {updates &&
              (past ? (
                <ol
                  key="timeline"
                  className="release-content pl-2"
                  aria-label="版本时间线"
                  tabIndex={0}
                >
                  {history.map(([version, description]) => (
                    <li
                      className="relative border-l pr-2 pb-4 pl-4 last:border-transparent last:pb-0"
                      key={version}
                    >
                      <span className="absolute top-1.5 -left-[4.5px] size-2 rounded-full border border-muted-foreground bg-popover" />
                      <strong className="text-sm font-medium tabular-nums">v{version}</strong>
                      <p className="mt-1 text-[13px] leading-relaxed text-muted-foreground">
                        {description}
                      </p>
                    </li>
                  ))}
                </ol>
              ) : (
                <>
                  <div key="latest" className="release-content space-y-4" tabIndex={0}>
                    <ul className="space-y-4">
                      {highlights.map(([Icon, title, desc]) => (
                        <li key={title} className="flex items-start gap-3">
                          <div className="rounded-lg border bg-muted/40 p-2">
                            <Icon className="size-4" strokeWidth={1.7} />
                          </div>
                          <div>
                            <strong className="text-sm font-medium">{title}</strong>
                            <p className="mt-0.5 text-[13px] leading-relaxed text-muted-foreground">
                              {desc}
                            </p>
                          </div>
                        </li>
                      ))}
                    </ul>
                    {isNews && sync.update && (
                      <p className="rounded-lg bg-muted/60 p-2 text-xs leading-relaxed">
                        本机插件仍可更新。若已更新，请重启客户端。
                      </p>
                    )}
                  </div>
                  <footer className="flex items-center justify-between gap-2 border-t pt-3">
                    <Button size="sm" variant="ghost" onClick={() => setPast(true)}>
                      <History /> 往期版本
                    </Button>
                    <Button size="sm" onClick={close}>
                      <Check /> 知道了
                    </Button>
                  </footer>
                </>
              ))}
            {message && (
              <p role="status" className="text-sm text-muted-foreground">
                {message}
              </p>
            )}
            {error && (
              <p role="alert" className="text-sm text-destructive">
                {error}
              </p>
            )}
          </section>
        </dialog>
      )}
    </>
  );
}
