import { useState } from "react";
import { ArrowUpRight, FileText, GitCompareArrows, Info } from "lucide-react";
import { Button } from "../ui/button";
import { MarkdownRenderer } from "../MarkdownRenderer";
import type { Page } from "./types";

export function Ink({ text, title }: { text: string; title?: string }) {
  const body =
    title && text.match(/^# ([^\r\n]+)\r?\n/)?.[1].trim() === title
      ? text.replace(/^# [^\r\n]+\r?\n(\r?\n)?/, "")
      : text;
  if (body.length > 160000)
    return <pre className="whitespace-pre-wrap break-words text-[13px] leading-6">{body}</pre>;
  return <MarkdownRenderer className="nb-ink" markdown={body} omitImages textOnlyLinks />;
}

export function Compare({
  before,
  after,
  first = "当前内容",
  second = "将发布",
}: {
  before: string;
  after: string;
  first?: string;
  second?: string;
}) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button
        size="xs"
        variant="outline"
        className="mb-3"
        aria-pressed={open}
        onClick={() => setOpen(!open)}
      >
        <GitCompareArrows />
        {open ? "收起对照" : "对照修改"}
      </Button>
      {open ? (
        <div className="nb-compare">
          <section>
            <h4>{first}</h4>
            <Ink text={before} />
          </section>
          <section>
            <h4>{second}</h4>
            <Ink text={after} />
          </section>
        </div>
      ) : (
        <Ink text={after} />
      )}
    </>
  );
}

const policies = {
  keep: "保留",
  hide: "随原稿下架",
  restore: "一同恢复",
  create: "新建",
  update: "更新",
};

export function Pages({ pages, open }: { pages: Page[]; open?: (slug: string) => void }) {
  if (!pages.length)
    return (
      <p className="nb-muted flex items-center gap-2">
        <Info size={14} />
        暂无 Wiki 引用这篇笔记
      </p>
    );
  return (
    <div className="nb-pages">
      {pages.map((p) => (
        <div key={p.slug}>
          <FileText size={15} />
          <div className="min-w-0 flex-1">
            <b>{p.title}</b>
            {p.reason && <p>{p.reason}</p>}
            {!!p.contributors?.length && <p>{p.contributors.map((x) => "@" + x).join("  ")}</p>}
            {p.policy === "hide" && !!p.backlinks?.length && (
              <p>来自 {p.backlinks.length} 个页面的链接会显示为概念缺口。</p>
            )}
          </div>
          {p.policy && <span>{policies[p.policy]}</span>}
          {open && (
            <Button
              variant="ghost"
              size="icon-sm"
              title={"打开「" + p.title + "」"}
              onClick={() => open(p.slug)}
            >
              <ArrowUpRight />
            </Button>
          )}
        </div>
      ))}
    </div>
  );
}
