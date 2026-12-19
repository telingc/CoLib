import { useEffect, useState } from "react";
import {
  ArchiveRestore,
  ArrowUpFromLine,
  FilePenLine,
  History,
  MessageSquareText,
  RotateCcw,
  Undo2,
} from "lucide-react";
import { Button } from "../ui/button";
import { Ink, Pages } from "./Content";
import { errorText, type Call, type NoteDetail, type Proposal } from "./types";

interface Props {
  note: NoteDetail;
  call: Call;
  busy: boolean;
  edit: (req: Proposal) => void;
  prepare: () => void;
  ask: (text: string) => void;
  open: (slug: string) => void;
}

export function NoteDetailPane({ note, call, busy, edit, prepare, ask, open }: Props) {
  const { latest, withdrawn, editions } = note;
  const [tab, setTab] = useState(note.active.path === latest.path ? "原稿" : "版本");
  const [selected, setSelected] = useState(
    note.active.path === latest.path ? (editions.at(-2)?.path ?? latest.path) : note.active.path,
  );
  const [other, setOther] = useState<NoteDetail>();
  const [newest, setNewest] = useState<NoteDetail>();
  const [failure, setFailure] = useState("");
  const [retry, setRetry] = useState(0);
  const current = latest.path === note.active.path ? note : newest;
  const old = selected === note.active.path ? note : other;
  const needCurrent = note.active.path !== latest.path && newest?.active.path !== latest.path;
  const needPast =
    tab === "版本" && selected !== note.active.path && other?.active.path !== selected;
  useEffect(() => {
    if (!needCurrent && !needPast) return;
    setFailure("");
    let active = true;
    const path = needCurrent ? latest.path : selected;
    void call<NoteDetail>({ action: "get", target: path })
      .then((data) => {
        if (!active) return;
        if (needCurrent) setNewest(data);
        else setOther(data);
      })
      .catch((e) => {
        if (active) setFailure(errorText(e));
      });
    return () => {
      active = false;
    };
  }, [call, needCurrent, needPast, latest.path, selected, retry]);
  function revise(from: NoteDetail) {
    edit({
      raw: {
        title: from.active.title,
        revision_of: latest.path,
        kind: latest.kind,
        note_date: latest.note_date,
        content: from.content,
      },
    });
  }
  return (
    <>
      <div className="nb-heading">
        <div className="nb-meta">
          <span>{withdrawn ? "已撤回" : "已发布"}</span>学习于 {latest.note_date}
        </div>
        <h2>{latest.title}</h2>
        <nav className="nb-tabs" aria-label="笔记内容">
          {["原稿", "版本", "引用"].map((t) => (
            <button key={t} aria-pressed={tab === t} onClick={() => setTab(t)}>
              {t}
            </button>
          ))}
        </nav>
      </div>
      <div className="nb-body" key={tab}>
        {withdrawn && (
          <p className="nb-hint">
            <ArchiveRestore />
            已从当前共享库撤回。这里可以查看各版原稿，恢复前会再次预览。
          </p>
        )}
        {failure && (
          <div role="alert">
            {failure}{" "}
            <Button size="xs" variant="outline" onClick={() => setRetry((x) => x + 1)}>
              重试
            </Button>
          </div>
        )}
        {tab === "原稿" && current && <Ink text={current.content} title={latest.title} />}
        {tab === "版本" && (
          <>
            <div className="nb-line">
              {editions
                .slice()
                .reverse()
                .map((v) => (
                  <button
                    key={v.path}
                    className="nb-edition"
                    aria-pressed={v.path === selected}
                    disabled={v.path === latest.path}
                    onClick={() => setSelected(v.path)}
                  >
                    <History size={14} />
                    <b>
                      第 {v.version} 版{v.path === latest.path ? " · 当前" : ""}
                    </b>
                    <time>{v.revised_on}</time>
                  </button>
                ))}
            </div>
            {latest.version === 1 ? (
              <p className="nb-muted">上传新版后可以在这里对照，原稿和学习日期都会保留。</p>
            ) : current?.active.path === latest.path && old?.active.path === selected ? (
              <>
                {!withdrawn && (
                  <Button
                    variant="outline"
                    size="sm"
                    className="mb-4"
                    disabled={busy}
                    onClick={() => revise(old)}
                  >
                    <RotateCcw />
                    以第 {old.active.version} 版新建修订
                  </Button>
                )}
                <div className="nb-compare">
                  <section>
                    <h4>第 {old.active.version} 版</h4>
                    <Ink text={old.content} />
                  </section>
                  <section>
                    <h4>当前 · 第 {latest.version} 版</h4>
                    <Ink text={current.content} />
                  </section>
                </div>
              </>
            ) : (
              !failure && <p className="nb-muted">正在读取版本…</p>
            )}
          </>
        )}
        {tab === "引用" && (
          <>
            <Pages pages={note.pages} open={open} />
            <p className="nb-muted mt-4 leading-6">
              {withdrawn
                ? "这里只列出仍保留的共编页面。恢复预览会列出能一同恢复的页面。"
                : "上传新版会保留原有引用。可以请 Agent 对照原稿整理 Wiki，核对后再发布修改。"}
            </p>
            {!withdrawn && (
              <Button
                size="sm"
                variant="outline"
                className="mt-3"
                disabled={busy}
                onClick={() =>
                  ask(
                    "请读取 CoLib 原稿 " +
                      latest.path +
                      " 和关联 Wiki，保留所有人的贡献，整理一份完整的 Wiki 修改建议。用 notes 准备待确认笔记并在当前看板展示，等我亲自确认，不要直接提交。",
                  )
                }
              >
                <MessageSquareText />请 Agent 整理 Wiki
              </Button>
            )}
          </>
        )}
      </div>
      <div className="nb-actions">
        <small>第 {latest.version} 版</small>
        <div className="flex-1" />
        {withdrawn ? (
          <Button size="sm" disabled={busy} onClick={prepare}>
            <ArrowUpFromLine />
            恢复发布
          </Button>
        ) : (
          <>
            <Button size="sm" variant="ghost" disabled={busy} onClick={prepare}>
              <Undo2 />
              撤回
            </Button>
            <Button
              size="sm"
              variant="outline"
              disabled={busy || !current || current.active.path !== latest.path}
              onClick={() => current && revise(current)}
            >
              <FilePenLine />
              上传新版
            </Button>
          </>
        )}
      </div>
    </>
  );
}
