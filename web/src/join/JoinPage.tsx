import { renderToStaticMarkup } from "react-dom/server";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader } from "@/components/ui/card";
import { Download, LoaderCircle } from "lucide-react";
import { JoinCover } from "./JoinCover";

export function renderJoin(version: string) {
  return renderToStaticMarkup(
    <main className="mx-auto w-full max-w-[560px]">
      <Card className="panel-surface join-card gap-0 overflow-hidden rounded-2xl py-0">
        <JoinCover />
        <CardHeader className="join-inner gap-2">
          <div className="flex items-center gap-3">
            <h1 id="heading" className="text-2xl font-semibold tracking-tight">
              CoLib
            </h1>
            <Badge
              id="version"
              variant="secondary"
              className="font-mono text-xs text-muted-foreground"
            >
              v{version}
            </Badge>
          </div>
          <CardDescription id="lead" className="leading-relaxed">
            by Fundamental Fysiks Group
          </CardDescription>
        </CardHeader>
        <CardContent className="join-inner">
          <p id="welcome" className="mb-3 text-sm font-medium [overflow-wrap:anywhere]" hidden />
          <Button asChild size="lg" className="join-download">
            <a id="download" href="./install/CoLib.zip" download="CoLib.zip">
              <Download aria-hidden="true" />
              Join now
            </a>
          </Button>
          <Button id="personal" type="button" size="lg" className="join-download" hidden>
            <Download data-idle="" />
            <LoaderCircle data-busy="" className="animate-spin" />
            <span id="action">Join now</span>
          </Button>
          <div
            id="mac"
            hidden
            className="mt-3 space-y-2 text-xs leading-relaxed text-muted-foreground"
          >
            <p>Apple Silicon · macOS 13 及以上</p>
            <p>安装后从「应用程序」打开 CoLib。添加第二台电脑时选「已有账号」。</p>
            <p>组内安装包未经 Apple 开发者签名和公证。若系统阻止打开，请用下方通用包。</p>
            <details>
              <summary className="cursor-pointer text-foreground">安装包 SHA-256</summary>
              <code id="mac-digest" className="mt-1 block break-all select-all" />
            </details>
            <a
              href="./install/CoLib.zip"
              download="CoLib.zip"
              className="inline-block font-medium text-foreground underline underline-offset-4"
            >
              下载通用 ZIP
            </a>
          </div>
          <div id="pair" className="space-y-3" hidden>
            <div id="pair-check" className="space-y-3" hidden>
              <p
                id="digits"
                aria-label="配对码"
                className="rounded-xl bg-muted py-3 text-center font-mono text-2xl font-medium tracking-[0.23em]"
              />
              <Button id="approve" className="join-download" type="button">
                确认接入这台电脑
              </Button>
            </div>
            <div id="pair-recover" className="space-y-3" hidden>
              <label className="block text-sm">
                未找到本次邀请，请在这里粘贴管理员私发的完整链接。
                <input
                  id="private-link"
                  autoComplete="off"
                  type="password"
                  spellCheck={false}
                  className="mt-3 h-10 w-full rounded-xl border bg-muted/40 px-3 text-sm"
                />
              </label>
              <Button id="recover" type="button" className="join-download">
                核对邀请
              </Button>
            </div>
          </div>
          <p
            id="feedback"
            className="join-hint"
            role="status"
            aria-live="polite"
            aria-atomic="true"
          />
          <Button asChild variant="outline" className="mt-1">
            <a hidden id="return" href="./join">
              返回下载页
            </a>
          </Button>
          <noscript>私人邀请需要启用 JavaScript。启用后请重新打开邀请链接。</noscript>
        </CardContent>
      </Card>
    </main>,
  );
}
