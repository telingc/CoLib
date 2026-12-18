export type Source = { name: string; uri: string; pdf?: Blob };
export type Review = { draft: string; name: string; sources: Source[] };
export const sourcePattern = /\.(png|jpe?g|webp|pdf)$/i;
export const maxDraftBytes = 2 << 20;
export const draftPattern = /\.(md|markdown|txt)$/i;
const empty: Review = { draft: "", name: "手写笔记.md", sources: [] };

function decode(text: string) {
  const binary = atob(text);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < bytes.length; ++i) bytes[i] = binary.charCodeAt(i);
  return bytes;
}

// A seeded page is produced by the local review.py helper, never by the service.
// Reject foreign and network-share URLs even in a manually edited seed.
export function initialReview(): Review & { error?: string } {
  const meta = document.querySelector<HTMLMetaElement>('meta[name="colib-review"]');
  const value = meta?.content;
  meta?.remove();
  if (!value || value.startsWith("_")) return empty;
  try {
    const bytes = decode(value);
    const seed = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
    if (
      typeof seed.draft !== "string" ||
      typeof seed.name !== "string" ||
      !Array.isArray(seed.sources)
    )
      throw Error();
    const sources: Source[] = seed.sources.map((uri: unknown) => {
      if (typeof uri !== "string" || !/^file:\/\/\/[^/\\]/i.test(uri)) throw Error();
      const url = new URL(uri);
      const path = decodeURIComponent(url.pathname);
      if (
        url.protocol !== "file:" ||
        url.host ||
        url.search ||
        url.hash ||
        /^\/[/\\]/.test(path) ||
        !sourcePattern.test(path)
      )
        throw Error();
      return { uri: url.href, name: path.slice(path.lastIndexOf("/") + 1) };
    });
    if (seed.pdf !== undefined) {
      if (
        typeof seed.pdf?.data !== "string" ||
        seed.pdf.data.length > 23_000_000 ||
        typeof seed.pdf.name !== "string" ||
        !/^[^\\/\0]+\.pdf$/i.test(seed.pdf.name) ||
        sources.length
      )
        throw Error();
      const pdf = new Blob([decode(seed.pdf.data)], { type: "application/pdf" });
      if (pdf.size > (16 << 20)) throw Error();
      sources.push({ name: seed.pdf.name, uri: "embedded", pdf });
    }
    return { draft: seed.draft, name: seed.name, sources };
  } catch {
    return { ...empty, error: "无法读取本地核对页。请重新选择原件和转写稿。" };
  }
}

export function saveMarkdown(draft: string, name: string, checked: boolean) {
  const url = URL.createObjectURL(new Blob([draft], { type: "text/markdown;charset=utf-8" }));
  const anchor = document.createElement("a");
  const stem = name.replace(draftPattern, "").replace(/[-·](草稿|已核对)$/, "");
  anchor.download = (stem || "手写笔记") + (checked ? "-已核对.md" : "-草稿.md");
  anchor.href = url;
  document.body.append(anchor);
  anchor.click();
  anchor.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), 30000);
}

export function doubts(text: string) {
  return Array.from(text.matchAll(/⟦待核[^⟧\r\n⟦]*⟧?/gu)).map((match) => {
    const label = match[0];
    const page = /第\s*(\d{1,4})\s*页/.exec(label);
    return { label, start: match.index!, page: page ? Number(page[1]) - 1 : null };
  });
}
