import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { App } from "@modelcontextprotocol/ext-apps";
import { ArrowLeft, Check, Copy, Ellipsis, RefreshCw, UserRoundPlus, Users, X } from "lucide-react";
import { Button } from "./ui/button";
import { Badge } from "./ui/badge";

interface Member {
  id: string;
  display_name: string;
  color: string;
  role: string;
  created: boolean;
  activated_at?: number;
  revoked: boolean;
  last_seen?: number;
  client?: string;
  version?: string;
  pending?: "join" | "restore" | "replace";
  expires_at?: number;
  cancel_id?: string;
}
interface Directory {
  members: Member[];
  viewer_id: string;
  latest: string;
}
type Operation = "issue" | "reinvite" | "restore" | "disable" | "cancel";
type Step = "list" | "detail" | "link" | Operation;
const captions = {
  list: "成员管理",
  detail: "成员详情",
  link: "私人邀请",
  issue: "邀请成员",
  reinvite: "重新邀请",
  restore: "恢复成员",
  disable: "停用成员",
  cancel: "取消邀请",
};

function formatTime(seconds?: number) {
  if (!seconds) return "暂无连接记录";
  const d = new Date(seconds * 1000);
  return d.toLocaleString("zh-CN", {
    ...(d.getFullYear() !== new Date().getFullYear() ? { year: "numeric" } : {}),
    month: "numeric",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
  });
}
function status(m: Member) {
  if (!m.created) return "等待激活";
  if (m.revoked) return "已停用";
  if (m.role === "admin") return "管理员";
  return m.last_seen || m.activated_at ? "已启用" : "尚未连接";
}
function subtitle(m: Member) {
  if (m.pending)
    return (
      { join: "邀请", restore: "恢复邀请", replace: "新邀请" }[m.pending] +
      "到期 " +
      formatTime(m.expires_at)
    );
  if (m.last_seen) return "最近连接 " + formatTime(m.last_seen);
  return "暂无连接记录";
}

// The directory and links only live inside the admin dialog. Never merge
// them into the shared snapshot, model context, storage or notifications.
export function MemberManager({ app }: { app: App }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button
        variant="ghost"
        size="xs"
        className="text-muted-foreground"
        aria-haspopup="dialog"
        onClick={() => setOpen(true)}
      >
        <Users />
        成员管理
      </Button>
      {open && <DirectoryDialog app={app} close={() => setOpen(false)} />}
    </>
  );
}

function DirectoryDialog({ app, close }: { app: App; close: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const address = useRef<HTMLTextAreaElement>(null);
  const [listing, setListing] = useState<Directory>();
  const [step, setStep] = useState<Step>("list");
  const [id, setId] = useState("");
  const [link, setLink] = useState<{ url: string; cancelId: string }>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [copied, setCopied] = useState(false);
  const selected = listing?.members.find((m) => m.id === id);
  const locked = useRef(false);
  const generation = useRef(0);
  useLayoutEffect(() => {
    const node = dialog.current!;
    node.showModal();
    return () => {
      generation.current++;
      node.close();
    };
  }, []);
  useLayoutEffect(() => {
    const node = dialog.current!;
    node.scrollTop = 0;
    (node.querySelector<HTMLElement>("input") ?? node.querySelector<HTMLElement>("h2"))?.focus();
  }, [step]);

  async function call(action: Operation | "list", memberId?: string, cancelId?: string) {
    const result = await app.callServerTool(
      {
        name: "app_invite",
        arguments: {
          action,
          ...(memberId ? { member_id: memberId } : {}),
          ...(cancelId ? { cancel_id: cancelId } : {}),
        },
      },
      { timeout: 12000 },
    );
    if (result.isError) {
      const item = result.content[0];
      throw new Error(item?.type === "text" ? item.text : "成员操作失败，请刷新后重试。");
    }
    return result;
  }
  function go(next: Step) {
    setStep(next);
    setNotice("");
    setError("");
    setCopied(false);
    if (next === "list" || next === "issue") {
      setId("");
      setLink(undefined);
    }
  }
  async function refresh(message = "") {
    const seq = ++generation.current;
    go("list");
    setBusy(true);
    setNotice(message);
    try {
      const result = await call("list");
      if (seq !== generation.current) return;
      const data = result._meta as unknown as Directory;
      if (!Array.isArray(data?.members) || !data.viewer_id)
        throw new Error("无法获取成员列表，请刷新或重新打开看板。");
      setListing(data);
    } catch (e) {
      if (seq === generation.current) {
        setListing(undefined);
        setError(e instanceof Error ? e.message : "请重试。");
      }
    } finally {
      if (seq === generation.current) setBusy(false);
    }
  }
  useEffect(() => {
    void refresh();
  }, [app]);
  function back() {
    if (link && step === "cancel") {
      go("link");
      return;
    }
    if (step === "link") {
      void refresh();
      return;
    }
    if (selected && step !== "detail" && step !== "issue") go("detail");
    else go("list");
  }

  async function submit(action: Operation) {
    if (busy || locked.current) return;
    if (!/^[a-z0-9_-]{1,32}$/.test(id)) {
      setError("请用 1–32 位小写字母、数字、连字符或下划线。");
      return;
    }
    if (action === "issue" && selected?.created) {
      setError("该账号已存在，请从成员详情重新邀请。");
      return;
    }
    setError("");
    setNotice("");
    locked.current = true;
    setBusy(true);
    try {
      const result = await call(
        action,
        id,
        action === "cancel" ? (link?.cancelId ?? selected?.cancel_id) : undefined,
      );
      if (action === "disable" || action === "cancel") {
        const info = result.structuredContent as
          | { disabled?: boolean; cancelled?: boolean }
          | undefined;
        if (action === "disable" ? info?.disabled !== true : typeof info?.cancelled !== "boolean")
          throw new Error("未收到操作回执，请刷新后确认。");
        await refresh(
          action === "disable"
            ? "已停用 @" + id + "。"
            : info?.cancelled
              ? "已取消邀请。"
              : "邀请已使用或失效，已刷新列表。",
        );
        return;
      }
      const url = result._meta?.invitation_url;
      const cancelId = result._meta?.cancel_id;
      if (
        typeof url !== "string" ||
        typeof cancelId !== "string" ||
        !url.includes("/join#clj_" + id + "_")
      )
        throw new Error("宿主未返回私人链接，请刷新后重新生成。");
      setLink({ url, cancelId });
      go("link");
    } catch (e) {
      setError(e instanceof Error ? e.message : "请检查连接后重试。");
    } finally {
      setBusy(false);
      locked.current = false;
    }
  }
  async function copy() {
    if (!link) return;
    try {
      await navigator.clipboard.writeText(link.url);
      setCopied(true);
      setNotice("已复制，请仅私发给本人。");
    } catch {
      address.current?.focus();
      address.current?.select();
      setNotice("链接已选中，请用系统快捷键复制。");
    }
  }
  const backButton = (
    <Button size="sm" variant="outline" disabled={busy} onClick={back}>
      返回
    </Button>
  );
  return (
    <dialog
      ref={dialog}
      aria-labelledby="members-heading"
      className="m-auto max-h-[90dvh] w-[min(26rem,94vw)] overflow-auto rounded-2xl border bg-background p-4 text-foreground shadow-lg backdrop:bg-black/30 sm:p-5"
      onCancel={(e) => {
        e.preventDefault();
        if (!busy) close();
      }}
      onKeyDown={(e) => e.stopPropagation()}
      onClick={(e) => {
        const b = e.currentTarget.getBoundingClientRect();
        if (
          !busy &&
          e.target === e.currentTarget &&
          (e.clientX < b.left || e.clientX > b.right || e.clientY < b.top || e.clientY > b.bottom)
        )
          close();
      }}
    >
      <header className="mb-4 flex items-center gap-2">
        {step !== "list" && (
          <Button
            variant="ghost"
            size="icon-xs"
            aria-label="返回上一级"
            disabled={busy}
            onClick={back}
          >
            <ArrowLeft />
          </Button>
        )}
        <h2
          id="members-heading"
          tabIndex={-1}
          className="mr-auto text-base font-semibold outline-none"
        >
          {captions[step]}
        </h2>
        {step === "list" && (
          <>
            <Button
              variant="ghost"
              size="icon-xs"
              aria-label="刷新成员"
              disabled={busy}
              onClick={() => void refresh()}
            >
              <RefreshCw className={busy ? "animate-spin" : ""} />
            </Button>
            <Button size="sm" onClick={() => go("issue")} disabled={busy}>
              <UserRoundPlus />
              邀请成员
            </Button>
          </>
        )}
        <Button
          variant="ghost"
          size="icon-xs"
          disabled={busy && step !== "list"}
          aria-label="关闭成员管理"
          onClick={close}
        >
          <X />
        </Button>
      </header>
      {step === "list" && (
        <div className="divide-y">
          {!listing && busy && (
            <p role="status" className="py-5 text-center text-sm text-muted-foreground">
              正在读取成员…
            </p>
          )}
          {listing?.members.map((m) => (
            <button
              key={m.id}
              type="button"
              disabled={busy}
              aria-label={"查看 @" + m.id + " 的详情"}
              onClick={() => {
                setId(m.id);
                go("detail");
              }}
              className="flex w-full cursor-pointer items-center gap-2 rounded-md py-3 text-left hover:bg-muted/60 focus-visible:ring-2 focus-visible:ring-ring"
            >
              <span
                aria-hidden="true"
                className="grid size-8 shrink-0 place-items-center rounded-full bg-muted text-sm font-semibold"
                style={
                  /^#[a-f0-9]{6}$/i.test(m.color)
                    ? {
                        backgroundColor:
                          "color-mix(in srgb, " + m.color + " 16%, var(--background))",
                        color: "color-mix(in srgb, " + m.color + " 60%, var(--foreground))",
                      }
                    : undefined
                }
              >
                {(m.display_name || m.id).slice(0, 1).toUpperCase()}
              </span>
              <span className="min-w-0 flex-1">
                <span className="block truncate text-sm font-medium">
                  {m.display_name || m.id}
                  {m.id === listing.viewer_id ? "（你）" : ""}
                </span>
                <span className="mt-0.5 block text-xs text-muted-foreground">{subtitle(m)}</span>
              </span>
              <Badge variant="secondary" className="shrink-0 text-[11px]">
                {status(m)}
              </Badge>
              <Ellipsis className="size-4 shrink-0 text-muted-foreground" />
            </button>
          ))}
        </div>
      )}
      {step === "detail" && selected && (
        <div className="space-y-4">
          <div className="rounded-xl bg-muted/50 p-3 text-sm">
            <div className="flex items-center justify-between gap-2">
              <strong className="break-all">@{id}</strong>
              <Badge variant="outline">{status(selected)}</Badge>
            </div>
            <dl className="mt-3 grid grid-cols-[auto_1fr] gap-x-4 gap-y-2 text-xs [&_dt]:text-muted-foreground">
              {selected.activated_at && (
                <>
                  <dt>最近激活</dt>
                  <dd>{formatTime(selected.activated_at)}</dd>
                </>
              )}
              {selected.created && (
                <>
                  <dt>最近连接</dt>
                  <dd>{formatTime(selected.last_seen)}</dd>
                  <dt>最近客户端</dt>
                  <dd>{selected.client || "暂无记录"}</dd>
                  <dt>本地组件</dt>
                  <dd>
                    {selected.version
                      ? "v" +
                        selected.version +
                        (selected.version === listing?.latest
                          ? " · 已是最新"
                          : " · 当前发布 v" + listing?.latest)
                      : "版本未知"}
                  </dd>
                </>
              )}
              {selected.pending && (
                <>
                  <dt>邀请</dt>
                  <dd>{subtitle(selected)}</dd>
                </>
              )}
            </dl>
          </div>
          {selected.role !== "admin" && (
            <div className="flex flex-wrap gap-2">
              <Button size="sm" onClick={() => go(selected.revoked ? "restore" : "reinvite")}>
                {selected.revoked ? "恢复成员" : "重新邀请"}
              </Button>
              {selected.pending && (
                <Button variant="outline" size="sm" onClick={() => go("cancel")}>
                  取消邀请
                </Button>
              )}
              {selected.created && !selected.revoked && (
                <Button
                  size="sm"
                  variant="ghost"
                  className="text-destructive"
                  onClick={() => go("disable")}
                >
                  停用成员
                </Button>
              )}
            </div>
          )}
        </div>
      )}
      {step === "issue" && (
        <form
          className="space-y-3"
          onSubmit={(e) => {
            e.preventDefault();
            void submit("issue");
          }}
        >
          <label className="block text-sm font-medium">
            新成员 ID
            <input
              required
              maxLength={32}
              autoComplete="off"
              spellCheck={false}
              autoCapitalize="none"
              placeholder="例如 alice"
              disabled={busy}
              value={id}
              onChange={(e) => {
                setId(e.target.value.toLowerCase().trim());
                setError("");
              }}
              className="mt-2 h-10 w-full rounded-lg border bg-background px-3 text-sm focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
            />
          </label>
          <p className="text-xs leading-relaxed text-muted-foreground">
            {selected?.pending ? "重新生成将使旧邀请失效。" : "链接有效期 24 小时，仅能激活一次。"}
          </p>
          <Button type="submit" className="w-full" disabled={busy || !id}>
            生成邀请链接
          </Button>
        </form>
      )}
      {step === "link" && link && (
        <>
          <p className="break-all text-sm">
            请只发给 <strong>@{id}</strong>。链接 24 小时内有效，可激活一次。
          </p>
          <textarea
            ref={address}
            aria-label="私人邀请链接"
            readOnly
            rows={3}
            value={link.url}
            onFocus={(e) => e.target.select()}
            className="my-3 w-full resize-none break-all rounded-xl border bg-muted/50 p-2.5 font-mono text-xs leading-relaxed"
          />
          <div className="flex flex-wrap justify-between gap-2">
            <Button variant="ghost" size="sm" onClick={() => void submit("cancel")} disabled={busy}>
              取消邀请
            </Button>
            <Button size="sm" disabled={busy} onClick={() => void copy()}>
              {copied ? (
                <>
                  <Check />
                  已复制
                </>
              ) : (
                <>
                  <Copy />
                  复制链接
                </>
              )}
            </Button>
          </div>
        </>
      )}
      {(step === "disable" || step === "restore" || step === "reinvite" || step === "cancel") && (
        <>
          <p className="break-all text-sm font-semibold">@{id}</p>
          <p className="mt-2 text-sm leading-relaxed text-muted-foreground">
            {step === "disable"
              ? "将立即停止该成员的访问并取消待用邀请。所有历史贡献都会保留。"
              : step === "cancel"
                ? "此链接及已配对但未激活的安装器将失效。现有账号不受影响。"
                : step === "restore"
                  ? "对方激活后恢复访问。原凭据不会重新生效。"
                  : selected?.created
                    ? "新链接激活前，旧凭据仍然有效。激活成功后，使用旧凭据的所有设备将断开。"
                    : "为尚未激活的成员生成一个新链接。"}
            {selected?.pending &&
              (step === "restore" || step === "reinvite") &&
              "生成后上一条邀请会立即失效。"}
          </p>
          <div className="mt-5 flex flex-wrap justify-end gap-2">
            {backButton}
            <Button
              variant={step === "disable" ? "destructive" : "default"}
              size="sm"
              disabled={busy}
              onClick={() =>
                void submit(step === "reinvite" && !selected?.created ? "issue" : step)
              }
            >
              {step === "disable"
                ? "确认停用"
                : step === "cancel"
                  ? "确认取消邀请"
                  : "生成邀请链接"}
            </Button>
          </div>
        </>
      )}
      {notice && (
        <p className="mt-3 text-xs text-muted-foreground" role="status">
          {notice}
        </p>
      )}
      {error && (
        <p className="mt-3 text-xs text-destructive" role="alert">
          {error}
        </p>
      )}
    </dialog>
  );
}
