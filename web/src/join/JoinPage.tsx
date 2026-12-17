import { renderToStaticMarkup } from "react-dom/server";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader } from "@/components/ui/card";
import { Separator } from "@/components/ui/separator";
import { tabsListVariants } from "@/components/ui/tabs";
import { Check, Copy, Download, LoaderCircle } from "lucide-react";
import { JoinCover } from "./JoinCover";

function CopyText({ text, label }: { text: string; label: string }) {
  return (
    <span className="copy-line">
      <code>{text}</code>
      <Button
        type="button"
        variant="ghost"
        size="icon-sm"
        aria-label={label}
        title={label}
        data-copy=""
      >
        <Copy />
        <Check className="copy-done" />
      </Button>
    </span>
  );
}

function Instructions() {
  return (
    <section aria-labelledby="steps-title" id="steps">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h2 id="steps-title" className="text-base font-semibold">
          安装步骤
        </h2>
        <div role="radiogroup" aria-label="操作系统" className={tabsListVariants()}>
          <label>
            <input type="radio" name="system" id="windows" defaultChecked className="sr-only" />
            Windows
          </label>
          <label>
            <input type="radio" name="system" id="unix" className="sr-only" />
            macOS / Linux
          </label>
        </div>
      </div>
      <ol className="join-steps">
        <li>
          <span className="for-windows">
            <span id="zip-steps">
              解压后双击 <code>Install-CoLib.cmd</code>。
            </span>
            <span id="exe-steps" hidden>
              双击 <code>CoLib-Setup.exe</code>，按提示确认。
            </span>
          </span>
          <span className="for-unix">
            解压后在该目录运行命令。需要 Python 3.9 或更高版本。
            <CopyText text="sh install.sh" label="复制安装命令" />
          </span>
        </li>
        <li>
          重启客户端，在新对话中输入
          <CopyText text="在标签页打开 CoLib 看板" label="复制开场白" />
        </li>
      </ol>
    </section>
  );
}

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
          <div id="pair" className="space-y-3" hidden>
            <div id="pair-check" className="space-y-3" hidden>
              <p className="text-sm text-muted-foreground">
                请核对本机安装器的配对码。只有两边一致时才确认。
              </p>
              <p
                id="digits"
                className="rounded-xl bg-muted py-3 text-center font-mono text-2xl font-medium tracking-[0.23em]"
              />
              <p id="replace" className="text-sm text-muted-foreground" hidden>
                本机成功激活后，旧凭据将在所有设备上失效。
              </p>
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
        <CardContent id="setup" className="join-inner pt-0">
          <Separator className="mb-5" />
          <Instructions />
        </CardContent>
      </Card>
      <span id="copy-status" className="sr-only" role="status" aria-live="polite" />
    </main>,
  );
}
