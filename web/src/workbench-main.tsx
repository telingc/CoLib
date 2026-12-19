import { useCallback, useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { App, applyDocumentTheme, applyHostStyleVariables } from "@modelcontextprotocol/ext-apps";
import { version } from "../package.json";
import { Button } from "@/components/ui/button";
import { AgentHandoff } from "@/components/AgentHandoff";
import { Workbench } from "@/components/notebook/Workbench";
import type { Call } from "@/components/notebook/types";
import { followSystemTheme, setPageTheme } from "@/lib/pageTheme";
import "./index.css";

type Session = { batch: string; secret: string; viewer: string; offline: boolean };
const app = new App(
  { name: "CoLib · 我的笔记", version },
  { availableDisplayModes: ["inline", "fullscreen"] },
);
const root = createRoot(document.getElementById("root")!);

function LocalApp({ session }: { session: Session }) {
  const [handoff, setHandoff] = useState("");
  const [notice, setNotice] = useState("");
  const sending = useRef(false);
  useEffect(() => {
    if (!notice) return;
    const timer = setTimeout(() => setNotice(""), 2500);
    return () => clearTimeout(timer);
  }, [notice]);

  const call: Call = useCallback(
    async <T,>(args: Record<string, unknown>) => {
      const res = await app.callServerTool(
        { name: "app_local", arguments: { ...args, batch: session.batch, secret: session.secret } },
        { timeout: args.action === "review" ? 95000 : 24000 },
      );
      if (res.isError || !res._meta) {
        const reason = res.content?.[0];
        throw new Error(reason?.type === "text" ? reason.text : "本机选稿连接已断开，请重新打开。");
      }
      return res._meta as T;
    },
    [session.batch, session.secret],
  );

  const ask = useCallback(
    async (text: string) => {
      if (sending.current) return;
      if (session.offline) {
        setNotice("只读验收模式，未发送请求。");
        return;
      }
      if (app.getHostCapabilities()?.message) {
        sending.current = true;
        try {
          const res = await app.sendMessage(
            { role: "user", content: [{ type: "text", text }] },
            { timeout: 10000 },
          );
          if (!res.isError) {
            setNotice("已发给当前对话");
            return;
          }
        } catch {
          // A delivery timeout is ambiguous. Never automatically send twice.
        } finally {
          sending.current = false;
        }
      }
      setHandoff(text);
    },
    [session.offline],
  );

  return (
    <>
      <Workbench call={call} ask={ask} viewer={session.viewer} offline={session.offline} />
      {handoff && <AgentHandoff text={handoff} onDismiss={() => setHandoff("")} />}
      {notice && (
        <div className="wb-notice" role="status">
          {notice}
        </div>
      )}
    </>
  );
}

let received = false;
let batch: string | undefined;
function accept(meta: unknown) {
  const s = meta as Session;
  if (!s?.batch || !s.secret || !s.viewer) return;
  received = true;
  root.render(<LocalApp key={s.batch} session={s} />);
}
function status(message: string, failed = false) {
  root.render(
    <div className="flex h-dvh flex-col items-center justify-center gap-4 p-6 text-center text-sm text-muted-foreground">
      <p role="status">{message}</p>
      {failed && (
        <Button size="sm" variant="outline" onClick={restore}>
          重新连接
        </Button>
      )}
    </div>,
  );
}
async function restore() {
  if (received) return;
  if (!batch) {
    status("请在笔记目录说「初始化 CoLib」，或从当前对话重新打开「我的笔记」。", true);
    return;
  }
  try {
    const reply = await app.callServerTool(
      { name: "workbench", arguments: { batch } },
      { timeout: 8000 },
    );
    if (!received) accept(reply._meta);
  } catch {
    /* Don't request another workspace on a stale tab. */
  }
  if (!received) status("未能恢复这次选稿，请在原设备重新打开。", true);
}

// Honour the device theme until the first explicit host theme arrives.
const stopSystemTheme = followSystemTheme();
status("正在读取本机选稿…");
app.ontoolinput = (input) => {
  if (typeof input.arguments?.batch === "string") batch = input.arguments.batch;
};
app.ontoolresult = (result) => {
  const data = result.structuredContent as { batch?: string } | undefined;
  if (typeof data?.batch === "string") batch = data.batch;
  accept(result._meta);
};
function context(ctx: NonNullable<ReturnType<App["getHostContext"]>>) {
  if (ctx.theme) {
    stopSystemTheme();
    applyDocumentTheme(ctx.theme);
    setPageTheme(ctx.theme === "dark");
  }
  if (ctx.styles?.variables) applyHostStyleVariables(ctx.styles.variables);
}
app.onhostcontextchanged = context;
void app
  .connect()
  .then(() => {
    const ctx = app.getHostContext();
    if (ctx) context(ctx);
    setTimeout(restore, 1600);
  })
  .catch(() => status("无法连接本机选稿，请重新打开 CoLib。"));
