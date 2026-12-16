import { useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Check, Copy, X } from "lucide-react";
import { Button } from "./ui/button";

// A context update is not a chat turn. If the host only accepts context,
// declined the message, or blocked the clipboard, keep the text recoverable.
export function AgentHandoff({ text, onDismiss }: { text: string; onDismiss: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const area = useRef<HTMLTextAreaElement>(null);
  const [state, setState] = useState<"idle" | "copied" | "selected">("idle");

  useLayoutEffect(() => {
    const node = dialog.current!;
    node.showModal();
    area.current?.select();
    return () => node.close();
  }, []);

  async function copy() {
    try {
      await navigator.clipboard.writeText(text);
      setState("copied");
    } catch {
      area.current?.focus();
      area.current?.select();
      setState("selected");
    }
  }

  return createPortal(
    <dialog
      ref={dialog}
      aria-labelledby="handoff-title"
      className="m-auto w-[min(29rem,94vw)] overflow-auto rounded-2xl border border-border bg-background p-4 text-foreground shadow-lg backdrop:bg-black/30"
      onCancel={(e) => {
        e.stopPropagation();
        e.preventDefault();
        onDismiss();
      }}
      onKeyDown={(e) => e.stopPropagation()}
      onClick={(e) => {
        e.stopPropagation();
        if (e.target === e.currentTarget) onDismiss();
      }}
    >
      <div className="space-y-3">
        <div className="flex items-center justify-between gap-2">
          <h2 id="handoff-title" className="text-sm font-semibold">
            发给我的 Agent
          </h2>
          <Button aria-label="关闭指令" size="icon-xs" variant="ghost" onClick={onDismiss}>
            <X />
          </Button>
        </div>
        <p className="text-xs leading-relaxed text-muted-foreground">
          未收到宿主的发送确认。请检查对话，若未发送，可复制以下内容到聊天框。
        </p>
        <textarea
          ref={area}
          aria-label="Agent 指令"
          className="block max-h-[42dvh] w-full resize-y rounded-lg border border-border bg-muted/55 p-2.5 text-[13px] leading-relaxed"
          readOnly
          rows={Math.min(8, Math.ceil(text.length / 21) + 1)}
          value={text}
        />
        <div className="flex items-center justify-end gap-2">
          <span className="min-w-0 text-xs text-muted-foreground" role="status">
            {state === "selected" && "已选中文本，请用系统复制快捷键"}
          </span>
          <Button size="sm" onClick={copy}>
            {state === "copied" ? (
              <>
                <Check />
                已复制
              </>
            ) : (
              <>
                <Copy />
                复制指令
              </>
            )}
          </Button>
        </div>
      </div>
    </dialog>,
    document.body,
  );
}
