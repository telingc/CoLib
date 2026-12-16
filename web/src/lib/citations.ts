import type { BookSummary } from "./types";

export function citedBook(source: string, books: BookSummary[]) {
  const citation = source.trim().toLowerCase();
  const title = citation.match(/《([^》]+)》/)?.[1].trim();
  const exact = books.filter((b) => {
    const name = b.title.trim().toLowerCase();
    return (
      name &&
      (title
        ? name === title
        : citation === name || citation.startsWith(name + " ·") || citation.startsWith(name + " §"))
    );
  });
  const tokens = title?.split(/\s+/).filter(Boolean);
  const candidates = exact.length
    ? exact
    : tokens && tokens.length >= 2
      ? books.filter((b) => tokens.every((t) => b.title.toLowerCase().split(/\s+/).includes(t)))
      : [];
  if (candidates.length !== 1) return;
  const book = candidates[0];
  // Strip the title first. "第1册" and "第3章" are not page numbers.
  const location = (
    title ? citation.replace(/《[^》]+》/, "") : citation.slice(book.title.trim().length)
  ).normalize("NFKC");
  const marker = location.match(/(?:\bpp?\.?\s*(\d+)|第\s*(\d+)\s*页)/i);
  const page = Number(marker?.[1] ?? marker?.[2]);
  return { book, page: page > 0 && page <= book.pages ? page : 1 };
}
