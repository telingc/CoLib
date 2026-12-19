import { useState } from "react";
import {
  ArrowUpFromLine,
  Check,
  CircleAlert,
  FilePenLine,
  LockKeyhole,
  MessageSquareText,
  Undo2,
} from "lucide-react";
import { Button } from "../ui/button";
import { Compare, Ink, Pages } from "./Content";
import { organizeNote, previewBody, verbs, type Review } from "./types";

interface Props {
  review: Review;
  viewer: string;
  busy: boolean;
  selected?: boolean;
  edit: () => void;
  decide: (action: "confirm" | "discard") => void;
  requestEdit: (feedback: string) => void;
}

export function ReviewPane({ review, viewer, busy, selected, edit, decide, requestEdit }: Props) {
  const { draft, request, impact, before } = review;
  const [discard, setDiscard] = useState(false);
  const [checked, setChecked] = useState(false);
  const [editing, setEditing] = useState(false);
  const [feedback, setFeedback] = useState(review.edit?.feedback ?? "");
  const raw = request?.raw;
  const previous = raw?.revision_of && before?.[raw.revision_of];
  const handwritten = raw?.kind === "handwritten";
  const publishing = draft.operation === "publish";
  const needsWiki = publishing && !!raw && !impact.pages.length;
  const removing = draft.operation === "withdraw";
  const kept = impact.pages.some((p) => p.policy === "keep");
  const action = raw?.revision_of ? "发布新版" : verbs[draft.operation];
  const targets = [
    ...(raw ? ["原稿"] : []),
    ...impact.pages.map((p) => (p.policy === "update" ? "更新" : "新建") + " · " + p.title),
  ];
  return (
    <>
      <div className="nb-heading">
        <div className="nb-meta">
          <span>待确认</span>
          {draft.origin === "agent" ? "Agent 建议" : "本人操作"}
        </div>
        <h2>{impact.title}</h2>
        {publishing && targets.length > 1 && (
          <nav className="nb-jump" aria-label="本次改动">
            {targets.map((label, index) => (
              <button
                key={index}
                title={label}
                onClick={() =>
                  document.getElementById("nb-part-" + index)?.scrollIntoView({ block: "start" })
                }
              >
                {label}
              </button>
            ))}
          </nav>
        )}
      </div>
      <div className="nb-body">
        {review.stale && (
          <p role="alert" className="nb-hint nb-warning">
            <CircleAlert />
            <span>预览已失效，请核对最新内容后重新准备。{review.warning}</span>
          </p>
        )}
        {draft.reason && <p className="nb-reason">{draft.reason}</p>}
        {publishing ? (
          <>
            <p className="nb-visibility">
              <LockKeyhole size={13} />
              确认前仅本人可见，发布后小组成员可读。
            </p>
            {!needsWiki && review.quota?.remaining === 0 && (
              <p className="nb-hint nb-warning" role="status">
                <CircleAlert />
                <span>核对时本小时的写入次数已用完。笔记已保留，可稍后再确认。</span>
              </p>
            )}
            {review.previous && (
              <details className="nb-sources mb-3">
                <summary>Agent 已修改 · 查看上版建议</summary>
                <p>{review.previous.feedback}</p>
                {review.previous.wiki_updates.map((wiki) => (
                  <Ink key={wiki.slug} text={previewBody(wiki, impact, viewer)} />
                ))}
                {!review.previous.wiki_updates.length && <p>上版仅包含原稿。</p>}
              </details>
            )}
            {review.edit && !needsWiki && (
              <p className="nb-reason">
                已保存修改意见，等待 Agent 返回新版 · {review.edit.feedback}
              </p>
            )}
            {raw && (
              <section id="nb-part-0">
                <h3>
                  {impact.raw_reused ? "复用已发布原稿" : raw.revision_of ? "原稿修订" : "原稿"}
                  <small>
                    第 {impact.version} 版 · 学习于 {impact.note_date}
                  </small>
                </h3>
                {previous ? (
                  <Compare before={previous} after={raw.content} />
                ) : (
                  <Ink text={raw.content} title={impact.title} />
                )}
                {needsWiki && (
                  <p className="nb-reason" role="status">
                    {review.edit
                      ? "等待 Agent 返回 Wiki。没有收到回应时，可以重新发送整理请求。"
                      : "先整理 Wiki，核对后笔记和 Wiki 一起发布。"}
                  </p>
                )}
              </section>
            )}
            {request?.wiki_updates?.map((wiki, i) => {
              const page = impact.pages[i];
              const body = previewBody(wiki, impact, viewer);
              return (
                <section id={"nb-part-" + (i + (raw ? 1 : 0))} key={wiki.slug}>
                  <h3>
                    {page.policy === "update" ? "更新 Wiki" : "新建 Wiki"}
                    <small>{page.slug}</small>
                  </h3>
                  {wiki.allow_shrink && (
                    <p className="nb-hint nb-warning">
                      <CircleAlert />
                      本建议允许大幅删减正文，请逐项核对。
                    </p>
                  )}
                  {before?.[wiki.slug] ? (
                    <Compare before={before[wiki.slug]} after={body} />
                  ) : (
                    <Ink text={body} title={impact.title} />
                  )}
                  <div className="nb-tags">
                    {wiki.tags.map((tag, i) => (
                      <span key={i}>{tag}</span>
                    ))}
                  </div>
                  <details className="nb-sources">
                    <summary>
                      来源与引证 · {page.contributors?.map((x) => "@" + x).join("、") || "教材"}
                    </summary>
                    {page.sources?.map((x) => (
                      <p key={x}>{x}</p>
                    ))}
                    {wiki.citations.map((x, i) => (
                      <p key={i}>{x}</p>
                    ))}
                  </details>
                </section>
              );
            })}
            {handwritten && (
              <label className="nb-check">
                <input
                  type="checkbox"
                  checked={checked}
                  onChange={(e) => setChecked(e.target.checked)}
                />
                我已对照手写原件核对公式和符号
              </label>
            )}
            {needsWiki ? null : editing ? (
              <div className="nb-feedback" data-colib-draft>
                <div className="flex flex-wrap gap-1">
                  {["保留原推导", "补充解释", "修正公式", "调整 Wiki 关联"].map((label) => (
                    <Button
                      key={label}
                      variant="outline"
                      size="xs"
                      onClick={() => setFeedback((old) => (old ? old + "，" : "") + label)}
                    >
                      {label}
                    </Button>
                  ))}
                </div>
                <textarea
                  aria-label="修改意见"
                  placeholder="希望 Agent 怎么修改润色稿？"
                  value={feedback}
                  onChange={(e) => setFeedback(e.target.value)}
                  maxLength={800}
                  autoFocus
                />
                <div className="flex items-center justify-end gap-2">
                  <Button size="sm" variant="ghost" onClick={() => setEditing(false)}>
                    取消
                  </Button>
                  <Button
                    size="sm"
                    disabled={busy || !feedback.trim() || feedback.length > 800}
                    onClick={() => {
                      requestEdit(feedback.trim());
                      setEditing(false);
                    }}
                  >
                    发送修改意见
                  </Button>
                </div>
              </div>
            ) : (
              <Button
                variant="outline"
                size="sm"
                className="mt-3"
                disabled={busy}
                onClick={() => setEditing(true)}
              >
                <MessageSquareText />
                {review.edit ? "重新交给 Agent" : "交给 Agent 修改"}
              </Button>
            )}
          </>
        ) : (
          <>
            <h3>{removing ? "撤回范围" : "恢复范围"}</h3>
            <p className="mb-3 leading-6">
              {removing
                ? "将从当前共享库撤回这篇笔记的全部 " +
                  impact.version +
                  " 个版本。原稿将保留在你的「已撤回」中。"
                : "将重新分享全部 " +
                  impact.version +
                  " 个版本，沿用学习日期 " +
                  impact.note_date +
                  "，不会覆盖现有文件。"}
            </p>
            <details className="nb-sources mb-5">
              <summary>查看版本清单</summary>
              {impact.editions?.map((v) => (
                <p key={v.path}>
                  第 {v.version} 版 · {v.title} · {v.revised_on}
                </p>
              ))}
            </details>
            <h3>关联 Wiki</h3>
            <Pages pages={impact.pages} />
            {kept && (
              <p className="nb-hint mt-4">
                <CircleAlert />
                {removing
                  ? "保留的页面仍可被检索，正文可能包含你的贡献。原稿引用会标记为已撤回。"
                  : "已保留的共编页将重新显示原稿，正文不变。"}
              </p>
            )}
            {removing && (
              <p className="nb-muted mt-5 leading-6">
                撤回不会修改你的本地笔记。Git 历史、备份、已下载的副本和他人引用仍可能保留原文。
              </p>
            )}
          </>
        )}
      </div>
      {!selected && (
        <div className="nb-actions">
          {discard ? (
            <>
              <span className="text-xs">取消这次投稿？</span>
              <div className="flex-1" />
              <Button size="sm" variant="ghost" disabled={busy} onClick={() => setDiscard(false)}>
                取消
              </Button>
              <Button
                size="sm"
                variant="destructive"
                disabled={busy}
                onClick={() => decide("discard")}
              >
                确认取消投稿
              </Button>
            </>
          ) : (
            <>
              <Button
                size="sm"
                variant="ghost"
                disabled={busy}
                onClick={() => (publishing ? setDiscard(true) : decide("discard"))}
              >
                {publishing ? "取消投稿" : removing ? "取消撤回" : "取消恢复"}
              </Button>
              <div className="flex-1" />
              {publishing && (
                <Button size="sm" variant="outline" disabled={busy} onClick={edit}>
                  <FilePenLine />
                  编辑
                </Button>
              )}
              {needsWiki ? (
                <Button
                  size="sm"
                  disabled={busy || review.stale}
                  onClick={() => requestEdit(organizeNote)}
                >
                  <MessageSquareText />
                  {review.edit ? "重新发送" : "整理 Wiki"}
                </Button>
              ) : (
                <Button
                  size="sm"
                  variant={removing ? "destructive" : "default"}
                  disabled={busy || review.stale || (handwritten && !checked)}
                  onClick={() => decide("confirm")}
                >
                  {removing ? <Undo2 /> : publishing ? <Check /> : <ArrowUpFromLine />}
                  {busy ? "处理中…" : "确认" + action}
                </Button>
              )}
            </>
          )}
        </div>
      )}
    </>
  );
}
