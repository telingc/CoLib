import { renderToStaticMarkup } from "react-dom/server";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardFooter, CardHeader } from "@/components/ui/card";
import { Separator } from "@/components/ui/separator";
import { tabsListVariants } from "@/components/ui/tabs";
import {
  Check,
  ChevronDown,
  Copy,
  Download,
  LoaderCircle,
  LockKeyhole,
  ShieldCheck,
} from "lucide-react";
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
          将 <code id="filename">CoLib.zip</code> 完整解压到新文件夹。
        </li>
        <li>
          <span className="for-windows">
            双击 <code>Install-CoLib.cmd</code>，按提示完成安装。
          </span>
          <span className="for-unix">
            在解压目录打开终端，运行以下命令。
            <span className="text-muted-foreground">需要 Python 3.9 或更高版本。</span>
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
              安装共学助手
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
            在 Codex 或 Antigravity 中和同伴一起读笔记、查教材、解题。
          </CardDescription>
        </CardHeader>
        <CardContent className="join-inner">
          <Button asChild size="lg" className="join-download">
            <a id="download" href="./install/CoLib.zip" download="CoLib.zip">
              <Download aria-hidden="true" />
              下载通用安装包
            </a>
          </Button>
          <Button id="personal" type="button" size="lg" className="join-download" hidden>
            <Download data-idle="" />
            <LoaderCircle data-busy="" className="animate-spin" />
            <span id="action">下载我的邀请包</span>
          </Button>
          <p id="privacy" className="join-hint text-muted-foreground">
            <LockKeyhole aria-hidden="true" />
            <span>更新时沿用本机账号。首次加入请打开管理员私发的邀请链接。</span>
          </p>
          <p
            id="feedback"
            className="join-hint"
            role="status"
            aria-live="polite"
            aria-atomic="true"
          />
          <Button asChild variant="outline" className="mt-1">
            <a hidden id="return" href="./join">
              已有账号，前往更新
            </a>
          </Button>
          <noscript>私人邀请需要启用 JavaScript。启用后请重新打开邀请链接。</noscript>
        </CardContent>
        <CardContent id="setup" className="join-inner pt-0">
          <Separator className="mb-5" />
          <Instructions />
        </CardContent>
        <CardFooter className="join-inner flex-col items-stretch">
          <Separator />
          <div className="relative">
            <details>
              <summary>
                <ShieldCheck className="size-4" aria-hidden="true" />
                安装与隐私
                <ChevronDown className="size-3.5" aria-hidden="true" />
              </summary>
              <p className="pb-5 text-[13px] leading-6 text-muted-foreground">
                仅配置当前用户已安装的 Codex 和 Antigravity，凭据保存在本机。安装不会上传笔记。
                旧配置会备份到 <code>~/.colib/backups/</code>。
                如需只配置一个客户端，请查看压缩包内的 <code>START-HERE.md</code>。
              </p>
            </details>
            <span className="absolute top-0 right-0 flex h-14 items-center text-xs font-semibold tracking-tight text-muted-foreground">
              CoLib
            </span>
          </div>
        </CardFooter>
      </Card>
      <span id="copy-status" className="sr-only" role="status" aria-live="polite" />
    </main>,
  );
}
