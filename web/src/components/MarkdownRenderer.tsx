import { memo, useId, useMemo } from "react";
import { readingBlocks } from "@/lib/reading";
import ReactMarkdown, { type Components } from "react-markdown";
import rehypeKatex from "rehype-katex";
import remarkGfm from "remark-gfm";
import remarkMath from "remark-math";
import { cn } from "@/lib/utils";

interface MarkdownRendererProps {
  markdown: string;
  className?: string;
  textOnlyLinks?: boolean;
  omitImages?: boolean;
  onSelectWikiSlug?: (slug: string, section?: string) => void;
  onOpenExternal?: (url: string) => void;
}

const WIKILINK_HASH_PREFIX = "#colib-wiki:";

/** Convert [[slug]] and [[slug|Label]] outside fenced and inline code into internal markdown links. */
function preprocessWikilinks(src: string): string {
  if (!src.includes("[[")) return src;
  const lines = src.split(/\r?\n/);
  let inFence = false;
  const outLines = lines.map((line) => {
    const trimmed = line.trim();
    if (trimmed.startsWith("```") || trimmed.startsWith("~~~")) {
      inFence = !inFence;
      return line;
    }
    if (inFence) return line;

    // Split by inline backticks so code spans remain untouched
    const segments = line.split(/(`[^`]*`)/g);
    return segments
      .map((seg, i) => {
        if (i % 2 === 1) return seg;
        return seg.replace(
          /\[\[([^[\]|]+?)(?:\|([^[\]]+?))?\]\]/g,
          (_m, rawTarget: string, rawLabel?: string) => {
            const [target, fragment] = rawTarget.split("#", 2);
            const cleanTarget = target.trim().replace(/\.md$/i, "");
            const section = fragment?.trim();
            if (!cleanTarget && !section) return _m;
            const slug = cleanTarget.includes("/")
              ? cleanTarget.split("/").pop() || cleanTarget
              : cleanTarget;
            const label = (rawLabel ?? (slug || section || "")).trim();
            const destination = section ? slug + "#" + section : slug;
            return `[${label}](${WIKILINK_HASH_PREFIX}${encodeURIComponent(destination)})`;
          },
        );
      })
      .join("");
  });
  return outLines.join("\n");
}

export const MarkdownRenderer = memo(function MarkdownRenderer({
  markdown,
  className,
  textOnlyLinks,
  omitImages,
  onSelectWikiSlug,
  onOpenExternal,
}: MarkdownRendererProps) {
  const processed = useMemo(() => preprocessWikilinks(markdown), [markdown]);
  const prefix = "colib-" + useId().replace(/[^a-z0-9_-]/gi, "") + "-";

  const components = useMemo<Components>(
    () => ({
      h1: ({ children }) => (
        <h1 className="mt-1 mb-2.5 text-[19px] font-semibold tracking-tight text-foreground">
          {children}
        </h1>
      ),
      h2: ({ children, id }) =>
        id === "footnote-label" ? (
          <div className="sr-only" id={prefix + id}>
            脚注
          </div>
        ) : (
          <h2 className="mt-6 mb-2 text-[17px] font-semibold tracking-tight text-foreground">
            {children}
          </h2>
        ),
      h3: ({ children }) => (
        <h3 className="mt-4 mb-1.5 text-[15px] font-semibold text-foreground/95">{children}</h3>
      ),
      h4: ({ children }) => (
        <h4 className="mt-2.5 mb-1 text-sm font-semibold text-foreground/90">{children}</h4>
      ),
      p: ({ children }) => (
        <p className="my-2 text-sm leading-[1.9] text-foreground/95">{children}</p>
      ),
      ul: ({ children }) => (
        <ul className="my-2 space-y-1 pl-4 text-sm leading-relaxed text-foreground/95 list-disc">
          {children}
        </ul>
      ),
      ol: ({ children }) => (
        <ol className="my-2 space-y-1 pl-4 text-sm leading-relaxed text-foreground/95 list-decimal">
          {children}
        </ol>
      ),
      li: ({ children, id }) => (
        <li className="leading-relaxed" id={id}>
          {children}
        </li>
      ),
      blockquote: ({ children }) => (
        <blockquote className="my-2.5 rounded-r-lg border-l-2 border-primary/45 bg-muted/45 px-3 py-2 text-sm text-muted-foreground">
          {children}
        </blockquote>
      ),
      hr: () => <div className="my-4 h-px bg-border/50" />,
      ...(omitImages && {
        img: ({ alt }: { alt?: string }) => (
          <span className="text-muted-foreground">[图片{alt ? " · " + alt : ""}]</span>
        ),
      }),
      a: ({ href = "", children, id }) => {
        if (href.startsWith("#" + prefix + "fn")) {
          return (
            <a
              id={id}
              href={href}
              className="font-medium text-foreground underline underline-offset-2"
              onClick={(e) => {
                e.preventDefault();
                const target = document.getElementById(href.slice(1));
                if (!target) return;
                target.scrollIntoView({ block: "nearest" });
                target.setAttribute("tabindex", "-1");
                target.focus({ preventScroll: true });
              }}
            >
              {children}
            </a>
          );
        }
        if (textOnlyLinks)
          return <span className="font-medium underline decoration-dotted">{children}</span>;
        if (href.startsWith(WIKILINK_HASH_PREFIX)) {
          let destination;
          try {
            destination = decodeURIComponent(href.slice(WIKILINK_HASH_PREFIX.length));
          } catch {
            return <span>{children}</span>;
          }
          if (!onSelectWikiSlug) return <span>{children}</span>;
          const [slug, section] = destination.split("#", 2);
          if ((!slug && !section) || /[\\/]/.test(slug)) return <span>{children}</span>;
          return (
            <button
              type="button"
              onClick={() => onSelectWikiSlug?.(slug, section)}
              className="mx-0.5 inline-flex cursor-pointer items-center rounded-md bg-muted/80 px-1.5 py-0.5 font-medium text-foreground underline decoration-foreground/30 underline-offset-2 transition-colors hover:bg-muted"
            >
              {children}
            </button>
          );
        }
        if (omitImages && !/^https?:\/\//i.test(href)) return <span>{children}</span>;
        return (
          <a
            href={href}
            target="_blank"
            rel="noopener noreferrer"
            onClick={(e) => {
              if (onOpenExternal && /^https?:\/\//i.test(href)) {
                e.preventDefault();
                onOpenExternal(href);
              }
            }}
            className="font-medium text-foreground underline decoration-foreground/35 underline-offset-2 hover:decoration-foreground"
          >
            {children}
          </a>
        );
      },
      code: ({ className: codeClass, children }) => {
        const isBlock = Boolean(codeClass && /language-/.test(codeClass));
        if (isBlock) {
          return (
            <code className={cn("font-mono text-xs leading-relaxed", codeClass)}>{children}</code>
          );
        }
        return (
          <code className="rounded bg-muted/85 px-1.5 py-0.5 font-mono text-xs text-foreground">
            {children}
          </code>
        );
      },
      pre: ({ children }) => (
        <pre className="my-2.5 overflow-x-auto rounded-lg bg-muted/65 p-3 font-mono text-xs leading-relaxed text-foreground">
          {children}
        </pre>
      ),
      table: ({ children }) => (
        <div className="my-3 overflow-x-auto rounded-lg bg-muted/35">
          <table className="w-full border-collapse text-left text-xs">{children}</table>
        </div>
      ),
      thead: ({ children }) => (
        <thead className="bg-muted/65 text-xs font-semibold text-foreground">{children}</thead>
      ),
      th: ({ children }) => <th className="px-3 py-2 font-semibold">{children}</th>,
      td: ({ children }) => (
        <td className="border-t border-border/35 px-3 py-1.5 text-foreground/90">{children}</td>
      ),
    }),
    [onSelectWikiSlug, onOpenExternal, omitImages, textOnlyLinks, prefix],
  );

  return (
    <div className={cn("min-w-0 break-words", className)}>
      <ReactMarkdown
        remarkPlugins={[remarkGfm, remarkMath]}
        remarkRehypeOptions={{
          clobberPrefix: prefix,
          footnoteLabel: "脚注",
          footnoteBackLabel: "返回正文",
        }}
        rehypePlugins={[readingBlocks, [rehypeKatex, { output: "mathml", throwOnError: false }]]}
        components={components}
      >
        {processed}
      </ReactMarkdown>
    </div>
  );
});
