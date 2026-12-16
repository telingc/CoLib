import { useLayoutEffect, useRef, useState } from "react";
import type { App } from "@modelcontextprotocol/ext-apps";
import { Check, Copy, UserRoundPlus, X } from "lucide-react";
import { Button } from "./ui/button";

interface Invitation {
  url: string;
  cancelId: string;
}

// This is mounted only for a live admin session. Nothing from the private
// receipt is copied into a dashboard payload, browser storage or model context.
export function MemberInvite({ app }: { app: App }) {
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
        <UserRoundPlus />
        邀请成员
      </Button>
      {open && <InviteDialog app={app} close={() => setOpen(false)} />}
    </>
  );
}

function InviteDialog({ app, close }: { app: App; close: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const address = useRef<HTMLTextAreaElement>(null);
  const [id, setId] = useState("");
  const [invite, setInvite] = useState<Invitation>();
  const [state, setState] = useState<"idle" | "busy" | "copied" | "selected">("idle");
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const busy = state === "busy";
  useLayoutEffect(() => {
    const node = dialog.current!;
    node.showModal();
    return () => node.close();
  }, []);
  async function submit() {
    if (busy) return;
    setError("");
    setNotice("");
    if (!/^[a-z0-9_-]{1,32}$/.test(id)) {
      setError("请用 1–32 位小写字母、数字、连字符或下划线。");
      return;
    }
    setState("busy");
    try {
      const result = await app.callServerTool({
        name: "app_invite",
        arguments: {
          action: invite ? "cancel" : "issue",
          member_id: id,
          ...(invite ? { cancel_id: invite.cancelId } : {}),
        },
      });
      if (result.isError) {
        const item = result.content[0];
        throw new Error(item && item.type === "text" ? item.text : "邀请操作失败，请重试。");
      }
      if (invite) {
        const cancelled = (result.structuredContent as { cancelled?: boolean } | undefined)
          ?.cancelled;
        if (typeof cancelled !== "boolean") throw new Error("缺少取消邀请回执，请核对后重试。");
        setNotice(cancelled ? "已取消邀请。" : "该邀请已使用或失效。已注册的账号不受影响。");
        setInvite(undefined);
        setId("");
      } else {
        const url = result._meta?.invitation_url;
        const cancelId = result._meta?.cancel_id;
        if (
          typeof url !== "string" ||
          typeof cancelId !== "string" ||
          !url.includes("/join#clj_" + id + "_")
        ) {
          throw new Error("宿主未返回私人链接。请让管理员在服务器使用 member invite 重新生成。");
        }
        setInvite({ url, cancelId });
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : "请检查连接并重试。");
    } finally {
      setState("idle");
    }
  }
  async function copy() {
    if (!invite) return;
    try {
      await navigator.clipboard.writeText(invite.url);
      setState("copied");
    } catch {
      address.current?.focus();
      address.current?.select();
      setState("selected");
    }
  }
  return (
    <dialog
      ref={dialog}
      aria-labelledby="invite-heading"
      className="m-auto w-[min(25rem,94vw)] overflow-auto rounded-2xl border bg-background p-5 text-foreground shadow-lg backdrop:bg-black/30"
      onCancel={(e) => {
        e.preventDefault();
        if (!busy) close();
      }}
      onClick={(e) => {
        if (e.target === e.currentTarget && !busy) close();
      }}
      onKeyDown={(e) => e.stopPropagation()}
    >
      <div className="flex items-center justify-between gap-3">
        <h2 id="invite-heading" className="text-base font-semibold">
          {invite ? "私人邀请" : "邀请成员"}
        </h2>
        <Button
          size="icon-xs"
          variant="ghost"
          disabled={busy}
          aria-label="关闭邀请"
          onClick={close}
        >
          <X />
        </Button>
      </div>
      {invite ? (
        <>
          <p className="mt-3 break-words text-sm">
            请只发给 <strong>@{id}</strong>。链接 24 小时内有效，可激活一次。
          </p>
          <textarea
            ref={address}
            aria-label="私人邀请链接"
            readOnly
            rows={3}
            value={invite.url}
            onFocus={(e) => e.target.select()}
            className="mt-3 w-full resize-none break-all rounded-xl border bg-muted/50 p-2.5 font-mono text-xs leading-relaxed"
          />
          <p role="status" className="text-xs text-muted-foreground">
            {state === "selected"
              ? "链接已选中，请用系统快捷键复制。"
              : "对方打开链接，下载并运行安装包即可。"}
          </p>
          <div className="mt-5 flex justify-between gap-2">
            <Button variant="ghost" size="sm" disabled={busy} onClick={() => void submit()}>
              取消邀请
            </Button>
            <Button size="sm" disabled={busy} onClick={() => void copy()}>
              {state === "copied" ? (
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
      ) : (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void submit();
          }}
          className="mt-4 space-y-3"
        >
          <label className="block text-sm font-medium">
            新成员 ID
            <input
              autoFocus
              maxLength={32}
              placeholder="例如 alice"
              disabled={busy}
              autoComplete="off"
              spellCheck={false}
              autoCapitalize="none"
              required
              className="mt-2 h-10 w-full rounded-lg border bg-background px-3 text-sm focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
              value={id}
              onChange={(e) => {
                setId(e.target.value.toLowerCase().trim());
                setError("");
                setNotice("");
              }}
            />
          </label>
          <p className="text-xs leading-relaxed text-muted-foreground">
            仅限新成员。再次生成会使该 ID 的旧邀请失效。
          </p>
          {notice && (
            <p role="status" className="text-sm">
              {notice}
            </p>
          )}
          <Button type="submit" className="w-full" disabled={busy || !id}>
            {busy ? "生成中…" : "生成邀请链接"}
          </Button>
        </form>
      )}
      {error && (
        <p role="alert" className="mt-3 text-xs text-destructive">
          {error}
        </p>
      )}
    </dialog>
  );
}
