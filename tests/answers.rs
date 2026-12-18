use colib::adapters::mcp_stdio::process_stdio_line;
use colib::core::{
    auth::create_member,
    config::AppConfig,
    db::{Db, MemberRecord},
    git,
    service::CoreService,
    vault::{content_sha256, init_vault, rebuild_derived_files},
};
use colib::prompts::PromptStore;
use serde_json::{json, Value};
use std::{fs, path::PathBuf, sync::Arc};
use tempfile::TempDir;

struct Lab {
    _root: TempDir,
    vault: PathBuf,
    service: CoreService,
    people: Vec<MemberRecord>,
}

impl Lab {
    fn new() -> Self {
        let root = TempDir::new().unwrap();
        let cfg = AppConfig::for_test(root.path().join("data"));
        let vault = cfg.vault_dir.clone();
        init_vault(&vault).unwrap();
        git::ensure_repo(&vault, &cfg.git_branch, None).unwrap();
        fs::write(
            vault.join("wiki/OPEN_QUESTIONS.md"),
            "# 测试\n\n## 待解\n\n## 已解决\n",
        )
        .unwrap();
        let db = Db::open_in_memory().unwrap();
        let people = ["xavier", "conway", "yukawa", "zermelo"]
            .into_iter()
            .map(|id| create_member(&db, id, id, id == "conway", None).unwrap().0)
            .collect();
        rebuild_derived_files(&vault, &db).unwrap();
        let service = CoreService::new(Arc::new(cfg), db, Arc::new(PromptStore::embedded()));
        Self {
            _root: root,
            vault,
            service,
            people,
        }
    }
    async fn tool(&self, who: usize, name: &str, args: Value) -> Value {
        let input = json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":name,"arguments":args}});
        let res = process_stdio_line(&self.service, &self.people[who], &input.to_string())
            .await
            .unwrap();
        assert!(res["result"].is_object(), "{res}");
        res["result"].clone()
    }
    async fn act(&self, who: usize, action: &str, mut args: Value) -> Value {
        args["action"] = json!(action);
        args["bounty_id"] = json!("Q-001");
        let res = self.tool(who, "app_bounty", args).await;
        assert!(res["structuredContent"].is_object(), "{res}");
        res["structuredContent"].clone()
    }
    async fn open(&self, scope: &str, body: &str) {
        let mut args = json!({"title":"不同的镜像解法","reward":"custom","reward_scope":scope});
        if !body.is_empty() {
            args["markdown_body"] = json!(body);
        }
        let response = self.tool(0, "app_open_bounty", args).await;
        assert_eq!(
            response["structuredContent"]["bounty_id"], "Q-001",
            "{response}"
        );
    }
    async fn claim(&self, who: usize) {
        let reply = self.act(who, "claim", json!({})).await;
        assert_eq!(reply["bounty"]["status"], "claimed", "{reply}");
    }
    fn notices(&self, who: usize, kind: &str) -> Vec<i64> {
        self.service
            .db
            .inbox(&self.people[who].id, None, false)
            .unwrap()
            .items
            .unwrap()
            .into_iter()
            .filter(|item| item.kind == kind)
            .map(|item| item.id)
            .collect()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn independent_threads_multiple_rounds_first_two_and_archive_by_author_only() {
    let l = Lab::new();
    l.open("first_two", "").await;
    let graph = fs::read(l.vault.join("graph.json")).unwrap();
    assert_eq!(
        l.act(1, "submit", json!({"message":"还未接榜"})).await["error_code"],
        "permission_denied"
    );
    for who in 1..=3 {
        l.claim(who).await;
    }
    let text = "## 原解 | 答案\n\n> 引文\n<!-- colib {} -->\n## 第二节\n\n$$x^2$$";
    let (a, b) = tokio::join!(
        l.act(1, "submit", json!({"message":text})),
        l.act(2, "submit", json!({"message":"另一个思路"}))
    );
    for res in [&a, &b] {
        assert_eq!(res["bounty"]["status"], "claimed", "{res}");
    }
    let mut first = l.service.bounty_status("Q-001").await.unwrap();
    let other_id = first.thread("yukawa").unwrap().submission_id.clone();
    assert!(l
        .service
        .archive_bounty(&l.people[0], "Q-001", &first.answers.as_ref().unwrap().sha)
        .await
        .is_err());
    assert_eq!(
        l.act(1, "release", json!({})).await["error_code"],
        "already_submitted"
    );
    for round in 1..=2 {
        let id = &first.thread("conway").unwrap().submission_id;
        assert_eq!(first.thread("conway").unwrap().round, round);
        assert_eq!(
            l.act(
                0,
                "request_changes",
                json!({"submission_id":id,"message":"  "})
            )
            .await["error_code"],
            "feedback_required"
        );
        assert_eq!(
            l.act(1, "accept", json!({"submission_id":id})).await["error_code"],
            "permission_denied"
        );
        let reply = l
            .act(
                0,
                "request_changes",
                json!({"submission_id":id,"message":format!("请补充第 {round} 点")}),
            )
            .await;
        assert!(reply["bounty"].is_object(), "{reply}");
        assert_eq!(
            l.act(0, "accept", json!({"submission_id":id})).await["error_code"],
            "submission_changed"
        );
        assert_eq!(
            l.act(
                1,
                "submit",
                json!({"submission_id":other_id,"message":"替别人提交"})
            )
            .await["error_code"],
            "submission_changed"
        );
        let args = json!({"request_id":format!("reply-{round}"),"bounty":{"action":"submit","bounty_id":"Q-001","submission_id":id,"message":format!("补充 {round}")}});
        let retry = l.tool(1, "commit", args.clone()).await;
        assert!(
            retry["structuredContent"]["bounty_id"] == "Q-001"
                && retry["structuredContent"]["commit_hash"].is_string(),
            "{retry}"
        );
        assert_eq!(
            l.tool(1, "commit", args).await["structuredContent"],
            retry["structuredContent"]
        );
        assert_eq!(
            l.act(0, "accept", json!({"submission_id":id})).await["error_code"],
            "submission_changed"
        );
        first = l.service.bounty_status("Q-001").await.unwrap();
    }
    for action in ["accept", "request_changes", "archive"] {
        let res = l
            .tool(
                0,
                "commit",
                json!({"bounty":{"action":action,"bounty_id":"Q-001","submission_id":other_id}}),
            )
            .await;
        assert_eq!(res["isError"], true);
    }
    let accepted = l.act(0, "accept", json!({"submission_id":other_id})).await;
    assert_eq!(accepted["bounty"]["status"], "claimed", "{accepted}");
    let previous = accepted["bounty"]["answers"]["sha"].clone();
    assert_eq!(
        l.act(0, "accept", json!({"submission_id":other_id})).await["error_code"],
        "submission_changed"
    );
    let third = l.act(3, "submit", json!({"message":"第三条路线"})).await;
    assert!(third["bounty"].is_object());
    assert_eq!(
        l.act(0, "archive", json!({"answers_sha":previous})).await["error_code"],
        "answers_changed"
    );
    let current = l.service.bounty_status("Q-001").await.unwrap();
    for member in ["zermelo", "conway"] {
        let decision = l
            .act(
                0,
                "accept",
                json!({"submission_id":current.thread(member).unwrap().submission_id}),
            )
            .await;
        assert_eq!(decision["bounty"]["status"], "claimed");
    }
    let current = l.service.bounty_status("Q-001").await.unwrap();
    for (index, id) in ["yukawa", "zermelo", "conway"].into_iter().enumerate() {
        let t = current.thread(id).unwrap();
        assert_eq!(t.accepted_rank, Some(index as u32 + 1));
        assert_eq!(t.rewarded, index < 2);
        assert!(!t.stale);
    }
    let sha = &current.answers.as_ref().unwrap().sha;
    assert_eq!(
        l.act(1, "archive", json!({"answers_sha":sha})).await["error_code"],
        "permission_denied"
    );
    let archived = l.act(0, "archive", json!({"answers_sha":sha})).await;
    assert_eq!(archived["bounty"]["status"], "solved", "{archived}");
    assert_eq!(archived["bounty"]["solved_by"], "yukawa");
    assert_eq!(
        l.act(2, "submit", json!({"message":"再一次"})).await["error_code"],
        "already_archived"
    );
    assert_eq!(l.notices(0, "submit").len(), 5);
    assert_eq!(l.notices(1, "request_changes").len(), 2);
    for who in 1..=3 {
        assert_eq!(l.notices(who, "accept").len(), 1);
    }
    let exact = l
        .tool(2, "locate", json!({"view":"bounties","queries":["q-001"]}))
        .await;
    let history = exact["structuredContent"]["bounties"][0]["discussion"]
        .as_array()
        .unwrap();
    assert_eq!(history.len(), 10);
    assert!(history.iter().any(|it| it["message"] == text));
    let summary = l.tool(2, "locate", json!({"view":"bounties"})).await;
    assert!(!summary.to_string().contains("原解"));
    assert!(!fs::read_to_string(l.vault.join("dashboard-data.json"))
        .unwrap()
        .contains("原解"));
    assert_eq!(fs::read(l.vault.join("graph.json")).unwrap(), graph);
    let rebuilt = rebuild_derived_files(&l.vault, &l.service.db).unwrap();
    assert_eq!(rebuilt.bounties[0].answers, current.answers);
    assert!(rebuilt.bounties[0].discussion.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn opening_acceptance_once_is_scoped_to_notice_member_and_ticket_even_after_bulk_read() {
    let l = Lab::new();
    l.open("all_submitters", "").await;
    l.claim(1).await;
    let a = l.act(1, "submit", json!({"message":"我的想法"})).await;
    let t = &a["bounty"]["answers"]["threads"][0];
    assert_eq!(t["rewarded"], true);
    let result = l
        .act(0, "accept", json!({"submission_id":t["submission_id"]}))
        .await;
    assert_eq!(result["bounty"]["status"], "claimed");
    let id = l.notices(1, "accept")[0];
    let other = l.notices(0, "submit")[0];
    let archived = l
        .act(
            0,
            "archive",
            json!({"answers_sha":result["bounty"]["answers"]["sha"]}),
        )
        .await;
    assert_eq!(archived["bounty"]["status"], "solved");
    assert_eq!(
        l.act(0, "detail", json!({"notice_id":id})).await["celebrate"],
        false
    );
    assert_eq!(
        l.act(1, "detail", json!({"notice_id":other})).await["celebrate"],
        false
    );
    assert_eq!(
        l.act(1, "status", json!({"notice_id":id})).await["celebrate"],
        false
    );
    assert_eq!(l.act(1, "detail", json!({})).await["celebrate"], false);
    l.tool(1, "app_seen", json!({"id":id,"through":true})).await;
    assert_eq!(l.service.db.inbox("conway", None, true).unwrap().unread, 0);
    let open = || l.act(1, "detail", json!({"notice_id":id}));
    let (mac, windows) = tokio::join!(open(), open());
    assert_eq!(
        [mac, windows]
            .iter()
            .filter(|d| d["celebrate"] == true)
            .count(),
        1
    );
    let again = open().await;
    assert_eq!(again["celebrate"], false);
    assert_eq!(again["bounty"]["discussion"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn obsolete_question_or_solution_prevents_acceptance_and_damaged_transcript_is_never_replaced(
) {
    let l = Lab::new();
    l.open("first", "题面 v1").await;
    l.claim(2).await;
    let page = l.vault.join("wiki/field.md");
    let wiki = "# 场\n\n$F=0$";
    fs::write(&page, wiki).unwrap();
    let body = content_sha256("题面 v1");
    let mut args = json!({"solution_slug":"field","solution_sha":content_sha256(wiki)});
    assert_eq!(
        l.act(2, "submit", args.clone()).await["error_code"],
        "body_changed"
    );
    args["body_sha"] = json!(body);
    let saved = l.act(2, "submit", args).await;
    let id = &saved["bounty"]["answers"]["threads"][0]["submission_id"];
    assert!(id.is_string(), "{saved}");
    fs::write(&page, "# 场\n修改").unwrap();
    assert_eq!(
        l.act(0, "accept", json!({"submission_id":id})).await["error_code"],
        "submission_outdated"
    );
    assert_eq!(
        l.act(2, "detail", json!({})).await["bounty"]["answers"]["threads"][0]["stale"],
        true
    );
    let edit = l
        .act(
            0,
            "edit",
            json!({"body_sha":body,"markdown_body":"题面 v2"}),
        )
        .await;
    let sha = &edit["bounty"]["body_sha"];
    fs::write(&page, wiki).unwrap();
    assert_eq!(
        l.act(0, "accept", json!({"submission_id":id})).await["error_code"],
        "submission_outdated"
    );
    let attempt = json!({"submission_id":id,"body_sha":sha,"message":"第二版"});
    let path = l.vault.join("bounties/Q-001.answers.md");
    let transcript = fs::read(&path).unwrap();
    fs::write(&path, "外部修改").unwrap();
    assert_eq!(
        l.act(2, "submit", attempt.clone()).await["error_code"],
        "answers_changed"
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), "外部修改");
    fs::write(&path, transcript).unwrap();
    let new = l.act(2, "submit", attempt).await;
    let latest = &new["bounty"]["answers"]["threads"][0];
    assert_eq!(latest["round"], 2, "{new}");
    let good = l
        .act(
            0,
            "accept",
            json!({"submission_id":latest["submission_id"]}),
        )
        .await;
    assert_eq!(good["bounty"]["answers"]["threads"][0]["rewarded"], true);
}
