import { useMemo } from "react";
import type { BookSummary, DashboardMember } from "./types";
import { useBookmarks } from "./bookmark";

export const formats = { book: "书籍", lecture: "讲义", paper: "论文", other: "资料" };
export type Format = keyof typeof formats;
const explicit: Record<Format, RegExp> = {
  lecture: /^(lectures?|slides?|notes?|handouts?|course|lecture[-_ ]notes|讲义|课件|笔记)$/i,
  paper: /^(papers?|article|preprint|journal|论文|期刊)$/i,
  book: /^(books?|textbook|monograph|书籍|教材|专著)$/i,
  other: /^(other|reference|form|exercise|其他|资料|试卷)$/i,
};

function category(book: BookSummary): Format {
  for (const format of Object.keys(explicit) as Format[]) {
    if (explicit[format].test(book.kind?.trim())) return format;
  }
  // Older uploads carry only "pdf". These display hints never change the catalogue.
  if (
    /讲义|讲稿|课件|课堂|笔记|讲座|自习单|\b(?:lecture[s]?|slides|handouts?|notes)\b/i.test(
      book.title,
    )
  )
    return "lecture";
  if (/论文|期刊|文献|\b(?:arxiv|preprint|paper)\b/i.test(book.title)) return "paper";
  if (/试卷|表格|作业|习题单|习题课|复习提纲|\b(?:worksheet|assignment|exam)\b/i.test(book.title))
    return "other";
  return "book";
}

export interface LibraryProps {
  uploadAction?: React.ReactNode;
  books: BookSummary[];
  memberMap: Record<string, DashboardMember>;
  viewerId?: string;
  onDownloadBook?: (id: string) => void;
}

export interface Volume {
  book: BookSummary;
  uploader: string;
  format: Format;
  page?: number;
  recent: number;
}

export function useShelf({ books, memberMap, viewerId }: LibraryProps, preview = false) {
  const positions = useBookmarks(viewerId);
  return useMemo(() => {
    const recent = new Map([...positions.keys()].map((id, i) => [id, i]));
    const items: Volume[] = [];
    for (const book of books) {
      const last = positions.get(book.id);
      const page =
        last &&
        last.pages === book.pages &&
        (!last.updated || !book.updated || last.updated === book.updated)
          ? last.page
          : undefined;
      const rank = page ? recent.get(book.id)! : Infinity;
      // The main dashboard needs only the first three by recency. Avoid
      // constructing a searchable index or sorting the library for a preview.
      if (
        preview &&
        items.length === 3 &&
        rank >= items[2].recent &&
        (rank !== items[2].recent || (book.updated || "") <= (items[2].book.updated || ""))
      )
        continue;
      const uploader = memberMap[book.uploader_id]?.display_name || book.uploader_id;
      items.push({ book, uploader, format: category(book), page, recent: rank });
      if (preview) {
        items.sort(readingOrder);
        if (items.length > 3) items.pop();
      }
    }
    return items;
  }, [positions, memberMap, books, preview]);
}

export const readingOrder = (a: Volume, b: Volume) =>
  a.recent - b.recent || (b.book.updated || "").localeCompare(a.book.updated || "");
