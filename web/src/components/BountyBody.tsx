import { useEffect, useRef, useState } from "react";
import { PenLine } from "lucide-react";
import { Button } from "@/components/ui/button";
import { BountyMarkdownEditor, bodyError } from "./BountyMarkdownEditor";
import { MarkdownRenderer } from "./MarkdownRenderer";
import type { UpdateBounty } from "@/lib/bounties";
import type { BountyEntry } from "@/lib/types";

interface Props {
  entry: BountyEntry;
  owner: boolean;
  onSaved: (fresh: BountyEntry) => void;
  busy: boolean;
  editing: boolean;
  onEditing: (editing: boolean) => void;
  onUpdate?: UpdateBounty;
  onRead?: (slug: string, section?: string) => boolean;
  onOpenExternal?: (url: string) => void;
}

export function BountyBody({
  entry,
  owner,
  onSaved,
  busy,
  editing,
  onEditing,
  onUpdate,
  onRead,
  onOpenExternal,
}: Props) {
  const [draft, setDraft] = useState({ sha: "", text: "" });
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const [discard, setDiscard] = useState(false);
  const editor = useRef<HTMLDivElement>(null);
  const sha = entry.body_sha ?? "";
  const text = entry.markdown_body ?? "";
  const canEdit = owner && entry.status !== "solved" && !!onUpdate;
  const stale = draft.sha !== sha || !canEdit;
  useEffect(() => {
    if (editing) editor.current?.scrollIntoView({ block: "nearest" });
  }, [editing]);

  async function save() {
    if (saving || !onUpdate || stale) return;
    setSaving(true);
    setError("");
    try {
      const fresh = await onUpdate(entry, "edit", { markdown_body: draft.text });
      if (!fresh.body_sha || fresh.body_sha === draft.sha)
        throw new Error("请同步后核对最新题面。");
      onSaved({ ...fresh, markdown_body: draft.text });
      onEditing(false);
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : "保存失败，草稿已保留。");
    } finally {
      setSaving(false);
    }
  }

  if (editing)
    return (
      <div ref={editor} data-colib-draft="" className="mt-4 space-y-3 border-t pt-3">
        <BountyMarkdownEditor
          editing
          value={draft.text}
          disabled={saving}
          onChange={(value) => {
            setDraft({ ...draft, text: value });
            setDiscard(false);
            setError("");
          }}
        />
        {stale ? (
          <p role="alert" className="text-xs text-destructive">
            题面或状态已变更。草稿仍保留，请复制后取消编辑，再核对最新版本。
          </p>
        ) : entry.answers?.threads.some((t) => t.status !== "accepted") ? (
          <p className="text-xs text-muted-foreground">
            修改后，未采纳的方案需按新题面重新提交。已经采纳的方案会保留。
          </p>
        ) : (
          entry.assessment &&
          !entry.assessment.stale && (
            <p className="text-xs text-muted-foreground">修改后原评阅会失效，需要重新评阅。</p>
          )
        )}
        {error && (
          <p role="alert" className="text-xs text-destructive">
            {error}
          </p>
        )}
        <div className="flex flex-wrap items-center justify-end gap-2">
          {discard ? (
            <>
              <Button size="sm" variant="ghost" onClick={() => setDiscard(false)}>
                继续编辑
              </Button>
              <Button size="sm" variant="destructive" onClick={() => onEditing(false)}>
                放弃修改
              </Button>
            </>
          ) : (
            <>
              <Button
                size="sm"
                variant="ghost"
                disabled={saving}
                onClick={() => (draft.text !== text ? setDiscard(true) : onEditing(false))}
              >
                取消编辑
              </Button>
              <Button
                size="sm"
                disabled={
                  stale ||
                  saving ||
                  !draft.text.trim() ||
                  draft.text === text ||
                  !!bodyError(draft.text)
                }
                onClick={() => void save()}
              >
                {saving ? "保存中…" : "保存题面"}
              </Button>
            </>
          )}
        </div>
      </div>
    );
  if (!text && sha && !editing) return null;
  if (!text && !canEdit) return null;
  return (
    <section aria-label="悬赏题面" className="mt-3">
      {text && (
        <MarkdownRenderer
          markdown={text}
          omitImages
          onOpenExternal={onOpenExternal}
          onSelectWikiSlug={
            onRead &&
            ((slug, section) =>
              setError(onRead(slug, section) ? "" : "没有找到唯一的关联笔记，请核对链接。"))
          }
        />
      )}
      {error && (
        <p role="alert" className="text-xs text-muted-foreground">
          {error}
        </p>
      )}
      {(canEdit || (entry.body_revision ?? 0) > 1) && (
        <div className="flex items-center justify-end gap-1.5 text-[11px] text-muted-foreground">
          {(entry.body_revision ?? 0) > 1 && <span>题面第 {entry.body_revision} 版</span>}
          {canEdit && (
            <Button
              size="xs"
              variant="ghost"
              disabled={busy}
              onClick={() => {
                setError("");
                setDraft({ sha, text });
                setDiscard(false);
                onEditing(true);
              }}
            >
              <PenLine />
              {text ? "编辑题面" : "补充题面"}
            </Button>
          )}
        </div>
      )}
    </section>
  );
}
