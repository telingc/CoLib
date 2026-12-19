use colib::adapters::mcp_stdio::process_stdio_line;
use colib::core::{
    auth::create_member,
    config::AppConfig,
    db::{Db, MemberRecord},
    git,
    service::CoreService,
    vault::init_vault,
};
use colib::prompts::PromptStore;
use serde_json::{json, Value};
use std::{fs, sync::Arc};
use tempfile::TempDir;

fn setup() -> (TempDir, CoreService, MemberRecord, MemberRecord) {
    let temp = TempDir::new().unwrap();
    let cfg = Arc::new(AppConfig::for_test(temp.path().join("data")));
    init_vault(&cfg.vault_dir).unwrap();
    git::ensure_repo(&cfg.vault_dir, &cfg.git_branch, None).unwrap();
    let db = Db::open(&cfg.db_path).unwrap();
    let (owner, _) = create_member(&db, "yukawa", "Yukawa", false, None).unwrap();
    let (admin, _) = create_member(&db, "conway", "Conway", true, None).unwrap();
    let s = CoreService::new(cfg, db, Arc::new(PromptStore::embedded()));
    (temp, s, owner, admin)
}

async fn invoke(s: &CoreService, user: &MemberRecord, name: &str, inputs: Value) -> Value {
    let req = json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":name,"arguments":inputs}});
    let result = process_stdio_line(s, user, &req.to_string()).await.unwrap();
    let out = &result["result"];
    if out["isError"] != true && name == "app_notes" {
        assert_eq!(out["content"], json!([]));
        assert!(out.get("structuredContent").is_none());
        out["_meta"].clone()
    } else {
        out["structuredContent"].clone()
    }
}
async fn app(s: &CoreService, user: &MemberRecord, args: Value) -> Value {
    invoke(s, user, "app_notes", args).await
}
async fn notes(s: &CoreService, user: &MemberRecord, args: Value) -> Value {
    invoke(s, user, "notes", args).await
}
async fn review(s: &CoreService, user: &MemberRecord, draft: &Value) -> Value {
    assert_eq!(draft["status"], "pending", "{draft}");
    let view = app(s, user, json!({"action":"get","draft_id":draft["id"]})).await;
    assert_eq!(view["stale"], false, "{view}");
    json!({"action":"confirm","draft_id":draft["id"],"guard":view["guard"]})
}
fn request() -> Value {
    json!({"raw":{"title":"Orbit","content":"# 轨道\n\n  我的推导 Ω  \r\n","note_date":"2025-01-25"},
        "wiki_updates":[{"slug":"orbit","tags":["轨道","orbit","周期","力场"],
            "markdown_body":"# 轨道\n\n椭圆推导 {{colib:raw-citation}}"}]})
}

#[tokio::test]
async fn same_proposal_across_devices_private_until_app_approval() {
    let (_tmp, s, owner, admin) = setup();
    let vault = &s.config.vault_dir;
    let first = notes(
        &s,
        &owner,
        json!({"action":"prepare","request":request(),"reason":"私密草稿说明"}),
    )
    .await;
    let id = &first["id"];
    assert!(id.is_string(), "{first}");
    assert!(first.get("guard").is_none());
    assert!(!vault.join("wiki/orbit.md").exists());
    assert!(!vault.join("raw/yukawa/2025/2025-01-25-orbit.md").exists());
    let view = json!({"action":"get","draft_id":id});
    assert_eq!(
        notes(&s, &admin, view.clone()).await["error_code"],
        "draft_missing"
    );
    assert_eq!(
        app(&s, &admin, view.clone()).await["error_code"],
        "draft_missing"
    );
    assert_eq!(
        notes(&s, &admin, json!({"action":"list"})).await["pending"],
        json!([])
    );
    assert!(notes(&s, &owner, view.clone()).await.get("guard").is_none());
    let board = invoke(
        &s,
        &owner,
        "dashboard",
        json!({"view":"notebook","draft_id":id}),
    )
    .await;
    assert_eq!(board["mode"], "notebook", "{board}");
    assert_eq!(board["draft_id"], *id);
    assert!(!board.to_string().contains("私密草稿说明"));
    assert!(!board.to_string().contains("我的推导"));
    let again = CoreService::new(
        s.config.clone(),
        Db::open(&s.config.db_path).unwrap(),
        Arc::new(PromptStore::embedded()),
    );
    let confirm = review(&again, &owner, &first).await;
    assert_eq!(
        notes(&again, &owner, confirm.clone()).await["error_code"],
        "manual_confirmation_required"
    );
    assert_eq!(
        app(&again, &admin, confirm.clone()).await["error_code"],
        "draft_missing"
    );
    assert_eq!(
        app(
            &again,
            &owner,
            json!({"action":"confirm","draft_id":id,"guard":"wrong"})
        )
        .await["error_code"],
        "draft_conflict"
    );
    let (res, replayed) = tokio::join!(
        app(&again, &owner, confirm.clone()),
        app(&again, &owner, confirm.clone())
    );
    assert_eq!(res["status"], "confirmed", "{res}");
    assert_eq!(res, replayed);
    let mut receipt = res.clone();
    assert_eq!(
        receipt.as_object_mut().unwrap().remove("viewer_id"),
        Some(json!(owner.id))
    );
    assert_eq!(
        notes(&again, &owner, json!({"action":"status","draft_id":id})).await["result"],
        receipt
    );
    let list = app(&again, &owner, json!({"action":"list"})).await;
    assert_eq!(list["clock"]["pending"], 0);
    assert_eq!(list["published"][0]["title"], "轨道");
    assert!(!list.to_string().contains("我的推导"));
    assert!(!fs::read_to_string(vault.join("LOG.md"))
        .unwrap()
        .contains("私密草稿说明"));
    assert_eq!(
        git::recent_commits(vault, 20)
            .unwrap()
            .iter()
            .filter(|c| c.message.contains("@yukawa"))
            .count(),
        1
    );
}

#[tokio::test]
async fn locked_git_keeps_approval_retryable_and_recovers_a_failed_withdrawal() {
    let (_temp, s, owner, _) = setup();
    let vault = &s.config.vault_dir;
    let lock = vault.join(".git/index.lock");
    let draft = notes(&s, &owner, json!({"action":"prepare","request":request()})).await;
    let approve = review(&s, &owner, &draft).await;
    fs::write(&lock, b"held by test").unwrap();
    assert_eq!(
        app(&s, &owner, approve.clone()).await["error_code"],
        "git_busy"
    );
    let wiki = vault.join("wiki/orbit.md");
    assert!(!wiki.exists());
    fs::remove_file(&lock).unwrap();
    let done = app(&s, &owner, approve).await;
    let target = done["raw_path"].as_str().unwrap();
    let original = vault.join(target);
    let bytes = (fs::read(&original).unwrap(), fs::read(&wiki).unwrap());
    let withdrawal = notes(
        &s,
        &owner,
        json!({"action":"prepare","operation":"withdraw","target":target}),
    )
    .await;
    let confirm = review(&s, &owner, &withdrawal).await;
    fs::write(&lock, b"held by test").unwrap();
    let failed = app(&s, &owner, confirm.clone()).await;
    assert_ne!(failed["status"], "confirmed", "{failed}");
    fs::remove_file(&lock).unwrap();
    assert_eq!(
        (fs::read(&original).unwrap(), fs::read(&wiki).unwrap()),
        bytes
    );
    let shelf = notes(&s, &owner, json!({"action":"list"})).await;
    assert_eq!(shelf["withdrawn"], json!([]), "{shelf}");
    assert_eq!(shelf["pending"][0]["id"], withdrawal["id"]);
    let retried = app(&s, &owner, confirm).await;
    assert_eq!(retried["status"], "confirmed", "{retried}");
    assert!(!original.exists() && !wiki.exists());
}

#[tokio::test]
async fn unreachable_git_remote_returns_one_durable_local_receipt() {
    let (temp, old, owner, _) = setup();
    let mut cfg = (*old.config).clone();
    // Deterministic failure without network or credential helpers.
    cfg.git_remote = Some(
        temp.path()
            .join("absent.git")
            .to_string_lossy()
            .into_owned(),
    );
    cfg.git_auto_push = true;
    let db = Db::open(&cfg.db_path).unwrap();
    let s = CoreService::new(Arc::new(cfg), db, Arc::new(PromptStore::embedded()));
    let draft = notes(
        &s,
        &owner,
        json!({"action":"prepare","request":request(),"request_id":"offline"}),
    )
    .await;
    let approve = review(&s, &owner, &draft).await;
    let result = app(&s, &owner, approve.clone()).await;
    assert_eq!(result["status"], "confirmed", "{result}");
    assert_eq!(result["sync_pending"], true, "{result}");
    assert!(result["commit_hash"].is_string());
    assert_eq!(app(&s, &owner, approve).await, result);
    assert_eq!(
        git::recent_commits(&s.config.vault_dir, 5).unwrap().len(),
        1
    );
    let shelf = notes(&s, &owner, json!({"action":"list"})).await;
    assert_eq!(shelf["pending"], json!([]));
    assert_eq!(shelf["published"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn reversible_withdrawal_preserves_all_original_bytes_and_study_dates() {
    let (_tmp, s, owner, admin) = setup();
    let vault = &s.config.vault_dir;
    let mut req = request();
    req["request_id"] = json!("first");
    let original = invoke(&s, &owner, "commit", req.clone()).await;
    let first = &original["raw_path"];
    let mut page = request()["wiki_updates"][0].clone();
    page["base_sha"] = original["wiki_pages"][0]["base_sha"].clone();
    let second=invoke(&s,&owner,"commit",json!({"request_id":"second","raw":{"title":"Orbit","content":"# 轨道修订\n\n改进的推导","revision_of":first},"wiki_updates":[page]})).await;
    let latest = &second["raw_path"];
    let paths = [
        first.as_str().unwrap(),
        latest.as_str().unwrap(),
        "wiki/orbit.md",
    ];
    let bytes: Vec<_> = paths
        .iter()
        .map(|path| fs::read(vault.join(path)).unwrap())
        .collect();
    let proposal = json!({"action":"prepare","operation":"withdraw","target":first});
    assert_eq!(
        notes(&s, &admin, proposal.clone()).await["error_code"],
        "permission_denied"
    );
    let d = notes(&s, &owner, proposal.clone()).await;
    assert_eq!(d["impact"]["version"], 2, "{d}");
    assert_eq!(d["impact"]["pages"][0]["policy"], "hide", "{d}");
    let confirmation = review(&s, &owner, &d).await;
    let done = app(&s, &owner, confirmation.clone()).await;
    assert_eq!(done["status"], "confirmed", "{done}");
    assert_eq!(done, app(&s, &owner, confirmation).await);
    for path in paths {
        assert!(!vault.join(path).exists());
    }
    assert!(s.db.get_wiki_node("orbit").unwrap().is_none());
    assert!(s.read_raw_note_on_demand(paths[0]).is_err());
    assert_eq!(
        app(&s, &owner, json!({"action":"list"})).await["withdrawn"][0]["path"],
        *latest
    );
    let get = json!({"action":"get","target":first});
    assert_eq!(
        app(&s, &admin, get.clone()).await["error_code"],
        "permission_denied"
    );
    let note = app(&s, &owner, get).await;
    assert_eq!(note["content"], req["raw"]["content"]);
    assert_eq!(note["latest"]["version"], 2);
    assert_eq!(note["latest"]["note_date"], "2025-01-25");
    assert_eq!(
        invoke(&s, &owner, "commit", req.clone()).await["error_code"],
        "request_reverted"
    );
    req["request_id"] = json!("different");
    assert_eq!(
        invoke(&s, &owner, "commit", req.clone()).await["error_code"],
        "note_withdrawn"
    );
    let status = notes(
        &s,
        &owner,
        json!({"action":"status","request_ids":["first","second","missing"]}),
    )
    .await;
    assert_eq!(
        status["statuses"],
        json!({"first":"withdrawn","second":"withdrawn","missing":"unknown"})
    );
    let restore = app(
        &s,
        &owner,
        json!({"action":"prepare","operation":"restore","target":latest}),
    )
    .await;
    let action = review(&s, &owner, &restore).await;
    let done = app(&s, &owner, action).await;
    assert_eq!(done["status"], "confirmed", "{done}");
    for (path, expected) in paths.iter().zip(bytes) {
        assert_eq!(fs::read(vault.join(path)).unwrap(), expected);
    }
    assert!(s.db.get_wiki_node("orbit").unwrap().is_some());
    assert_eq!(
        app(&s, &owner, json!({"action":"list"})).await["withdrawn"],
        json!([])
    );
    let d = notes(&s, &owner, proposal).await;
    assert_eq!(d["impact"]["pages"][0]["policy"], "hide", "{d}");
}

#[tokio::test]
async fn a_peer_edit_invalidates_withdrawal_and_the_shared_derivation_survives() {
    let (_tmp, s, owner, peer) = setup();
    let initial = invoke(&s, &owner, "commit", request()).await;
    let raw = &initial["raw_path"];
    let proposal = json!({"action":"prepare","operation":"withdraw","target":raw});
    let old = app(&s, &owner, proposal.clone()).await;
    let approve = review(&s, &owner, &old).await;
    let mut update = request()["wiki_updates"][0].clone();
    update["markdown_body"] = json!("# 轨道\n\n另一位成员贡献的推导");
    update["base_sha"] = initial["wiki_pages"][0]["base_sha"].clone();
    let changed = invoke(&s, &peer, "commit", json!({"wiki_updates":[update]})).await;
    assert!(changed["commit_hash"].is_string(), "{changed}");
    let path = s.config.vault_dir.join("wiki/orbit.md");
    let text = fs::read(&path).unwrap();
    assert_eq!(
        app(&s, &owner, approve).await["error_code"],
        "draft_conflict"
    );
    assert!(s.read_raw_note_on_demand(raw.as_str().unwrap()).is_ok());
    let fresh = app(&s, &owner, proposal).await;
    assert_eq!(fresh["impact"]["pages"][0]["policy"], "keep", "{fresh}");
    let confirm = review(&s, &owner, &fresh).await;
    let result = app(&s, &owner, confirm).await;
    assert_eq!(result["status"], "confirmed", "{result}");
    assert_eq!(text, fs::read(&path).unwrap());
    let wiki = invoke(
        &s,
        &peer,
        "read",
        json!({"targets":["orbit"],"with_sources":true}),
    )
    .await;
    let src = &wiki["items"][0]["sources"][0];
    assert_eq!(src["withdrawn"], true, "{wiki}");
    assert!(src.get("markdown").is_none() && src.get("url").is_none());
    assert!(!wiki.to_string().contains("我的推导"));
    let mut update = request()["wiki_updates"][0].clone();
    update["markdown_body"] = json!("# 轨道\n\n再次校对");
    update["base_sha"] = changed["wiki_pages"][0]["base_sha"].clone();
    let changed = invoke(&s, &peer, "commit", json!({"wiki_updates":[update]})).await;
    assert!(changed["commit_hash"].is_string(), "{changed}");
}

#[tokio::test]
async fn app_edit_replaces_the_review_and_same_name_reuse_never_overwrites() {
    let (_tmp, s, owner, peer) = setup();
    let a = notes(&s, &owner, json!({"action":"prepare","request":request()})).await;
    let token = review(&s, &owner, &a).await;
    let mut edit = token.clone();
    edit["action"] = json!("prepare");
    edit["request"] = request();
    edit["request"]["raw"]["content"] = json!("# 轨道\n\n本人修改");
    assert_eq!(
        notes(&s, &owner, edit.clone()).await["error_code"],
        "manual_confirmation_required"
    );
    let b = app(&s, &owner, edit).await;
    let new = review(&s, &owner, &b).await;
    assert_eq!(app(&s, &owner, token).await["error_code"], "draft_conflict");
    let done = app(&s, &owner, new).await;
    let root = &done["raw_path"];
    let withdraw = app(
        &s,
        &owner,
        json!({"action":"prepare","operation":"withdraw","target":root}),
    )
    .await;
    let confirm = review(&s, &owner, &withdraw).await;
    assert_eq!(app(&s, &owner, confirm).await["status"], "confirmed");
    let restore = notes(
        &s,
        &owner,
        json!({"action":"prepare","operation":"restore","target":root}),
    )
    .await;
    let confirm = review(&s, &owner, &restore).await;
    let other = invoke(&s, &peer, "commit", request()).await;
    assert!(other["commit_hash"].is_string());
    let path = s.config.vault_dir.join("wiki/orbit.md");
    let text = fs::read(&path).unwrap();
    assert_eq!(
        app(&s, &owner, confirm).await["error_code"],
        "draft_conflict"
    );
    assert_eq!(text, fs::read(&path).unwrap());
    let collision = invoke(
        &s,
        &owner,
        "commit",
        json!({"raw":{"title":"Orbit","content":"另一份同名笔记","note_date":"2025-01-25"},
        "wiki_updates":[{"slug":"second-orbit","tags":["轨道","讨论","力场","周期"],"markdown_body":"# 第二份轨道笔记\n\n{{colib:raw-citation}}"}]}),
    )
    .await;
    assert!(
        collision["raw_path"]
            .as_str()
            .unwrap()
            .ends_with("orbit-2.md"),
        "{collision}"
    );
    let mut discard = review(
        &s,
        &owner,
        &notes(
            &s,
            &owner,
            json!({"action":"prepare","request":{"raw":{"title":"案","content":"草稿"}}}),
        )
        .await,
    )
    .await;
    discard["action"] = json!("discard");
    assert_eq!(
        app(&s, &owner, discard.clone()).await["status"],
        "discarded"
    );
    discard["action"] = json!("confirm");
    assert_eq!(
        app(&s, &owner, discard).await["error_code"],
        "draft_conflict"
    );
}

#[tokio::test]
async fn preview_pins_the_default_day_and_inherits_handwriting_for_the_review() {
    let (_temp, s, owner, _) = setup();
    let draft = notes(
        &s,
        &owner,
        json!({"action":"prepare","request":{"raw":{
            "title":"计算过程","content":"v1","kind":" handwritten ","transcription_confirmed":true
        },"wiki_updates":request()["wiki_updates"]}}),
    )
    .await;
    let view = app(&s, &owner, json!({"action":"get","draft_id":draft["id"]})).await;
    assert_eq!(view["request"]["raw"]["kind"], "handwritten");
    assert_eq!(
        view["request"]["raw"]["note_date"],
        view["impact"]["note_date"]
    );
    assert!(view["impact"]["note_date"].is_string());
    let approve = review(&s, &owner, &draft).await;
    let first = app(&s, &owner, approve).await;
    assert_eq!(first["status"], "confirmed", "{first}");
    let changed = notes(
        &s,
        &owner,
        json!({"action":"prepare","request":{"raw":{
            "title":"计算过程","content":"v2","kind":"note","revision_of":first["raw_path"],
            "transcription_confirmed":true
        }}}),
    )
    .await;
    let revision = app(&s, &owner, json!({"action":"get","draft_id":changed["id"]})).await;
    assert_eq!(
        revision["request"]["raw"]["kind"], "handwritten",
        "{revision}"
    );
    assert_eq!(revision["impact"]["version"], 2);
    assert_eq!(revision["stale"], false);
}

#[tokio::test]
async fn draft_rejects_invalid_updates_and_unconfirmed_transcriptions() {
    let (_tmp, s, owner, _) = setup();
    for req in [
        json!({"bounty":{"action":"open","title":"不能夹带悬赏"}}),
        json!({"raw":{"title":"手写","kind":"handwritten","content":"未核对"}}),
        json!({"raw":{"title":"手写","kind":"handwritten","content":"⟦待核：公式⟧","transcription_confirmed":true}}),
        json!({"raw":{"title":"未来","note_date":"2200-01-01","content":"不可发布"}}),
        json!({"wiki_updates":[{"slug":"orbit","tags":[],"markdown_body":"不符合格式"}]}),
    ] {
        let err = notes(&s, &owner, json!({"action":"prepare","request":req})).await;
        assert!(err["error_code"].is_string(), "{err}");
    }
    assert_eq!(
        app(&s, &owner, json!({"action":"list"})).await["pending"],
        json!([])
    );
    let first = invoke(&s, &owner, "commit", request()).await;
    let mut wiki = request()["wiki_updates"][0].clone();
    wiki["base_sha"] = first["wiki_pages"][0]["base_sha"].clone();
    wiki["markdown_body"] = json!("# 轨道\n\n合并新思路");
    let d = notes(
        &s,
        &owner,
        json!({"action":"prepare","request":{"wiki_updates":[wiki]}}),
    )
    .await;
    let view = app(&s, &owner, json!({"action":"get","draft_id":d["id"]})).await;
    assert!(view["before"]["orbit"]
        .as_str()
        .unwrap()
        .contains("椭圆推导"));
    assert_eq!(view["impact"]["pages"][0]["sources"][0], first["raw_path"]);
}

#[tokio::test]
async fn local_import_receipt_follows_the_draft_across_approval_and_restoration() {
    let (_tmp, s, owner, other) = setup();
    let key = "note-12345678";
    let input = json!({"action":"prepare","request_id":key,"request":request()});
    let d = notes(&s, &owner, input.clone()).await;
    assert_eq!(notes(&s, &owner, input.clone()).await["id"], d["id"]);
    let mut changed = input.clone();
    changed["request"]["raw"]["title"] = json!("different");
    assert_eq!(
        notes(&s, &owner, changed).await["error_code"],
        "request_id_conflict"
    );
    let checked = json!({"action":"status","request_ids":[key]});
    assert_eq!(
        notes(&s, &owner, checked.clone()).await["drafts"][key],
        d["id"]
    );
    assert_eq!(
        notes(&s, &other, checked.clone()).await["statuses"][key],
        "unknown"
    );
    let mut bypass = request();
    bypass["request_id"] = json!(key);
    assert_eq!(
        invoke(&s, &owner, "commit", bypass).await["error_code"],
        "manual_confirmation_required"
    );
    let token = review(&s, &owner, &d).await;
    assert_eq!(app(&s, &owner, token).await["status"], "confirmed");
    let saved = invoke(
        &s,
        &owner,
        "locate",
        json!({"view":"receipt","request_id":key}),
    )
    .await;
    assert_eq!(
        notes(&s, &owner, checked.clone()).await["statuses"][key],
        "saved"
    );
    for (op, state) in [("withdraw", "withdrawn"), ("restore", "saved")] {
        let draft = app(
            &s,
            &owner,
            json!({"action":"prepare","operation":op,"target":saved["receipt"]["raw_path"]}),
        )
        .await;
        let token = review(&s, &owner, &draft).await;
        let result = app(&s, &owner, token).await;
        assert_eq!(result["status"], "confirmed", "{result}");
        assert_eq!(
            notes(&s, &owner, checked.clone()).await["statuses"][key],
            state
        );
    }
    assert_eq!(
        invoke(
            &s,
            &owner,
            "locate",
            json!({"view":"receipt","request_id":key})
        )
        .await,
        saved
    );
}

#[tokio::test]
async fn updated_clients_must_review_notebook_writes_but_can_still_open_bounties() {
    let (_tmp, s, mut owner, _) = setup();
    owner.client_version = Some("0.7.1".into());
    let reply = process_stdio_line(
        &s,
        &owner,
        r#"{"jsonrpc":"2.0","method":"tools/list","id":4}"#,
    )
    .await
    .unwrap();
    let find = |name: &str| {
        reply["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["name"] == name)
            .unwrap()
    };
    assert!(find("commit")["inputSchema"]["properties"]
        .get("raw")
        .is_none());
    assert!(
        find("notes")["inputSchema"]["properties"]["request"]["properties"]["raw"]["properties"]
            ["note_date"]
            .is_object()
    );
    assert_eq!(
        find("app_notes")["_meta"]["ui"]["visibility"],
        json!(["app"])
    );
    let rejected = invoke(&s, &owner, "commit", request()).await;
    assert_eq!(rejected["error_code"], "manual_confirmation_required");
    let d = notes(&s, &owner, json!({"action":"prepare","request":request()})).await;
    assert_eq!(d["status"], "pending");
    let q = invoke(
        &s,
        &owner,
        "commit",
        json!({"bounty":{"action":"open","title":"一个很大的问题"}}),
    )
    .await;
    assert!(q["bounty_id"].is_string(), "{q}");
    owner.client_version = Some("0.7.0".into());
    assert!(invoke(&s, &owner, "commit", request()).await["raw_path"].is_string());
}

#[tokio::test]
async fn edit_ticket_is_member_scoped_single_use_and_never_publishes() {
    let (_tmp, s, owner, other) = setup();
    let first = notes(
        &s,
        &owner,
        json!({"action":"prepare","request":request(),"request_id":"batch-issue"}),
    )
    .await;
    let id = &first["id"];
    let initial = app(&s, &owner, json!({"action":"get","draft_id":id})).await;
    let ask = json!({"action":"request_edit","draft_id":id,"guard":initial["guard"],"feedback":"保留原推导"});
    assert_eq!(
        notes(&s, &owner, ask.clone()).await["error_code"],
        "manual_confirmation_required"
    );
    assert!(app(&s, &other, ask.clone()).await["ticket"].is_null());
    let old = app(&s, &owner, ask.clone()).await;
    let latest = app(&s, &owner, ask.clone()).await;
    let agent = notes(&s, &owner, json!({"action":"get","draft_id":id})).await;
    assert!(agent["guard"].is_null());
    assert_eq!(agent["edit"]["ticket"], latest["ticket"]);
    let mut modify = json!({"action":"prepare","draft_id":id,"request":agent["request"],"edit_ticket":old["ticket"]});
    modify["request"]["wiki_updates"][0]["markdown_body"] =
        json!("# 轨道\n\n补充椭圆推导 {{colib:raw-citation}}");
    assert_eq!(
        notes(&s, &owner, modify.clone()).await["error_code"],
        "draft_conflict"
    );
    modify["edit_ticket"] = latest["ticket"].clone();
    assert!(notes(&s, &other, modify.clone()).await["id"].is_null());
    let mut tamper = modify.clone();
    tamper["request"]["raw"]["content"] = json!("另一个原稿");
    assert_eq!(
        notes(&s, &owner, tamper).await["error_code"],
        "original_changed"
    );
    let new = notes(&s, &owner, modify.clone()).await;
    assert_eq!(new["status"], "pending", "{new}");
    assert!(notes(&s, &owner, modify.clone()).await["id"].is_null());
    let replacement = notes(&s, &owner, json!({"action":"status","draft_id":id})).await;
    assert_eq!(replacement["result"]["replacement"], new["id"]);
    let current = app(&s, &owner, json!({"action":"get","draft_id":new["id"]})).await;
    assert_eq!(current["previous"]["feedback"], "保留原推导");
    assert_eq!(
        current["previous"]["wiki_updates"],
        agent["request"]["wiki_updates"]
    );
    assert_eq!(current["request"]["raw"], agent["request"]["raw"]);
    let status = json!({"action":"status","request_ids":["batch-issue"]});
    assert_eq!(
        notes(&s, &owner, status.clone()).await["drafts"]["batch-issue"],
        new["id"]
    );
    assert!(!s.config.vault_dir.join("wiki/orbit.md").exists());
    let wrong = json!({"action":"confirm","draft_id":new["id"],"guard":initial["guard"]});
    assert_eq!(app(&s, &owner, wrong).await["error_code"], "draft_conflict");
    let decided = app(&s, &owner, review(&s, &owner, &new).await).await;
    let result = notes(&s, &owner, status).await;
    assert_eq!(result["statuses"]["batch-issue"], "saved");
    assert_eq!(result["paths"]["batch-issue"], decided["raw_path"]);
    assert!(
        !fs::read_to_string(s.config.vault_dir.join("wiki/orbit.md"))
            .unwrap()
            .contains("保留原推导")
    );
}

#[tokio::test]
async fn raw_only_requires_member_review_of_its_wiki_even_after_retry_or_legacy_upload() {
    let (_temp, s, owner, admin) = setup();
    let raw = json!({"content":"我想试试另一条路。","title":"一个想法"});
    let direct = invoke(&s, &owner, "commit", json!({"raw":raw})).await;
    assert_eq!(direct["error_code"], "wiki_required");
    let manual = app(
        &s,
        &owner,
        json!({"action":"prepare","request":{"raw":raw}}),
    )
    .await;
    let id = &manual["id"];
    let ticket = &manual["edit"]["ticket"];
    assert!(ticket.is_string());
    let action = review(&s, &owner, &manual).await;
    assert_eq!(
        app(&s, &owner, action.clone()).await["error_code"],
        "wiki_required"
    );
    assert!(s.dashboard_overview().unwrap().activities.is_empty());
    let original = notes(&s, &owner, json!({"action":"get","draft_id":id})).await;
    assert_eq!(original["edit"]["ticket"], *ticket);
    assert_eq!(original["request"]["raw"]["content"], raw["content"]);
    let update = json!({"action":"prepare","draft_id":id,"edit_ticket":ticket,
        "request":{"wiki_updates":request()["wiki_updates"]}});
    let mut tampered = update.clone();
    tampered["request"]["raw"] = json!({"content":"改写","title":"一个想法"});
    assert_eq!(
        notes(&s, &owner, tampered).await["error_code"],
        "original_changed"
    );
    assert_eq!(
        notes(&s, &admin, update.clone()).await["error_code"],
        "draft_missing"
    );
    let mut empty = update.clone();
    empty["request"] = json!({"wiki_updates":[]});
    assert_eq!(
        notes(&s, &owner, empty).await["error_code"],
        "wiki_required"
    );
    let revised = notes(&s, &owner, update.clone()).await;
    assert_eq!(revised["status"], "pending", "{revised}");
    assert_eq!(
        notes(&s, &owner, update).await["error_code"],
        "draft_conflict"
    );
    assert_eq!(
        app(&s, &owner, action).await["error_code"],
        "draft_conflict"
    );
    let preview = notes(&s, &owner, json!({"action":"get","draft_id":revised["id"]})).await;
    assert_eq!(preview["request"]["raw"], original["request"]["raw"]);
    assert!(preview.get("edit").is_none() && preview.get("previous").is_none());
    assert!(s.dashboard_overview().unwrap().activities.is_empty());
    let legacy = notes(
        &s,
        &owner,
        json!({"action":"prepare","request":{"raw":raw}}),
    )
    .await;
    let legacy_check = review(&s, &owner, &legacy).await;
    assert_eq!(
        app(&s, &owner, legacy_check).await["error_code"],
        "wiki_required"
    );
    let query = json!({"action":"batch","draft_ids":[legacy["id"],revised["id"]]});
    let rows = app(&s, &owner, query.clone()).await;
    assert_eq!(rows["quota"]["remaining"], s.config.member_hourly_limit);
    assert!(rows["quota"]["next_in_seconds"].is_null());
    assert!(!rows.to_string().contains("另一条路"));
    assert!(!rows.to_string().contains("椭圆推导"));
    assert_eq!(
        rows["items"][legacy["id"].as_str().unwrap()]["bulk_eligible"],
        false
    );
    assert!(rows["items"][legacy["id"].as_str().unwrap()]["guard"].is_null());
    let eligible = &rows["items"][revised["id"].as_str().unwrap()];
    assert_eq!(eligible["bulk_eligible"], true);
    assert!(eligible["guard"].is_string());
    assert!(notes(&s, &owner, query.clone())
        .await
        .get("items")
        .is_none());
    assert_eq!(app(&s, &admin, query).await["error_code"], "draft_missing");
    assert!(s.dashboard_overview().unwrap().activities.is_empty());
    let result = app(
        &s,
        &owner,
        json!({"action":"confirm","draft_id":revised["id"],"guard":eligible["guard"]}),
    )
    .await;
    assert_eq!(result["status"], "confirmed", "{result}");
    let original_path = result["raw_path"].as_str().unwrap();
    let after = app(
        &s,
        &owner,
        json!({"action":"batch","draft_ids":[legacy["id"]]}),
    )
    .await;
    assert_eq!(
        after["quota"]["remaining"],
        s.config.member_hourly_limit - 1
    );
    assert!((1..=3601).contains(&after["quota"]["next_in_seconds"].as_u64().unwrap()));
    let wiki = fs::read_to_string(s.config.vault_dir.join("wiki/orbit.md")).unwrap();
    assert!(wiki.contains(original_path));
    assert!(fs::read_to_string(s.config.vault_dir.join(original_path))
        .unwrap()
        .contains("另一条路"));
}

#[tokio::test]
async fn old_raw_receipts_are_replayable_but_new_raw_only_keys_are_rejected() {
    let (_tmp, s, owner, _) = setup();
    let raw = request()["raw"].clone();
    let prior = s
        .commit_identified(
            &owner,
            serde_json::from_value(json!({"raw":raw})).unwrap(),
            Some("prior".into()),
        )
        .await
        .unwrap();
    let replay = invoke(
        &s,
        &owner,
        "commit",
        json!({"raw":raw,"request_id":"prior"}),
    )
    .await;
    assert_eq!(replay["raw_path"], json!(prior.raw_path));
    let denied = invoke(&s, &owner, "commit", json!({"raw":raw,"request_id":"new"})).await;
    assert_eq!(denied["error_code"], "wiki_required");
    assert!(s.db.receipt(&owner.id, "new", None).unwrap().is_none());
}
