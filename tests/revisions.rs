mod common;
use colib::adapters::mcp_stdio::process_stdio_line;
use colib::core::{
    auth::create_member,
    config::AppConfig,
    db::{Db, MemberRecord},
    git,
    service::CoreService,
    vault::{init_vault, rebuild_derived_files},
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
async fn call(service: &CoreService, who: &MemberRecord, name: &str, args: Value) -> Value {
    let input = json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":name,"arguments":args}});
    let res = process_stdio_line(service, who, &input.to_string())
        .await
        .unwrap();
    assert!(res["result"]["structuredContent"].is_object(), "{res}");
    res["result"]["structuredContent"].clone()
}
// Historical data can contain uncited editions. Seed it through the storage
// layer so the public MCP interface never has to permit raw-only publishing.
async fn archive(s: &CoreService, owner: &MemberRecord, req: Value) -> Value {
    let saved = s
        .commit_knowledge(owner, serde_json::from_value(req).unwrap())
        .await
        .unwrap();
    serde_json::to_value(saved).unwrap()
}

fn page(body: &str) -> Value {
    json!({"slug":"orbit","tags":["轨道","orbit","周期","力场"],"markdown_body":body})
}
const DAY: &str = "2020-02-29";

#[tokio::test]
async fn revisions_keep_original_study_day_and_citations_across_restart() {
    let (_temp, s, owner, admin) = setup();
    let vault = &s.config.vault_dir;
    let original = "# 轨道\r\n\r\n  v1  \r\n";
    let mut update = page("# 轨道\n\n原推导 {{colib:raw-citation}}");
    let peer = archive(
        &s,
        &admin,
        json!({"raw":{"title":"另一条推导","content":"对照推导","note_date":DAY}}),
    )
    .await;
    update["sources"] = json!([peer["raw_path"]]);
    let saved = call(
        &s,
        &owner,
        "commit",
        json!({"raw":{"title":"orbit","content":original,"note_date":DAY},"wiki_updates":[update]}),
    )
    .await;
    let root = saved["raw_path"].as_str().unwrap();
    assert_eq!(root, "raw/yukawa/2020/2020-02-29-orbit.md");
    let first_bytes = fs::read(vault.join(root)).unwrap();
    let mut wiki = page("# 轨道\n\n考虑椭圆轨道 {{colib:raw-citation}}");
    wiki["base_sha"] = saved["wiki_pages"][0]["base_sha"].clone();
    let req = json!({"request_id":"edit-orbit","raw":{"title":"orbit","revision_of":root,"content":"# 轨道\n\n  v2  \n"},"wiki_updates":[wiki]});
    let second = call(&s, &owner, "commit", req.clone()).await;
    let path = "raw/yukawa/2020/2020-02-29-orbit--v2.md";
    assert_eq!(second["raw_path"], path, "{second}");
    assert_eq!(second["raw_revision"]["number"], 2);
    assert_eq!(second["raw_revision"]["root"], root);
    assert_eq!(second["raw_revision"]["previous"], root);
    assert_eq!(second["note_date"], DAY);
    let today = chrono::Utc::now().date_naive().to_string();
    assert_eq!(second["raw_revision"]["revised_on"], today);
    let another = CoreService::new(
        s.config.clone(),
        Db::open(&s.config.db_path).unwrap(),
        Arc::new(PromptStore::embedded()),
    );
    assert_eq!(call(&another, &owner, "commit", req.clone()).await, second);
    let replay = archive(&another, &owner, json!({"raw":req["raw"]})).await;
    assert_eq!(replay["raw_reused"], true, "{replay}");
    assert_eq!(replay["raw_path"], path);
    assert_eq!(replay["commit_hash"], second["commit_hash"]);
    let same = archive(
        &another,
        &owner,
        json!({"raw":{"title":"orbit","revision_of":path,"content":"# 轨道\n\n  v2  \n"}}),
    )
    .await;
    assert_eq!(same["raw_path"], path);
    assert_eq!(same["raw_reused"], true);
    let second_bytes = fs::read(vault.join(path)).unwrap();
    let mut update = page("# 轨道\n\n三次校订 {{colib:raw-citation}}");
    update["base_sha"] = second["wiki_pages"][0]["base_sha"].clone();
    let third=call(&another,&owner,"commit",json!({"raw":{"title":"换名","content":"# 三稿\n\nv3","revision_of":path},"wiki_updates":[update]})).await;
    let newest = "raw/yukawa/2020/2020-02-29-orbit--v3.md";
    assert_eq!(third["raw_path"], newest, "{third}");
    assert_eq!(third["raw_revision"]["previous"], path);
    assert_eq!(third["raw_revision"]["root"], root);
    assert_eq!(third["raw_revision"]["number"], 3);
    assert_eq!(fs::read(vault.join(root)).unwrap(), first_bytes);
    assert_eq!(fs::read(vault.join(path)).unwrap(), second_bytes);
    let result = call(
        &another,
        &admin,
        "read",
        json!({"targets":[root,path,newest,"orbit"],"with_sources":true}),
    )
    .await;
    let items = &result["items"];
    assert_eq!(items[0]["markdown"], original, "{result}");
    assert_eq!(items[0]["latest_raw"], newest);
    assert_eq!(items[1]["raw_revision"]["number"], 2);
    assert_eq!(items[1]["latest_raw"], newest);
    assert_eq!(items[2]["latest_raw"], Value::Null);
    assert_eq!(items[3]["updated"], today);
    let refs = items[3]["sources"].as_array().unwrap();
    assert_eq!(refs.len(), 4);
    assert_eq!(
        refs.iter().filter(|it| it["member_id"] == "conway").count(),
        1
    );
    let own: Vec<_> = refs
        .iter()
        .filter(|it| it["member_id"] == "yukawa")
        .map(|it| it["path"].as_str().unwrap())
        .collect();
    assert_eq!(own, vec![newest, path, root]);
    assert!(items[3]["markdown"]
        .as_str()
        .unwrap()
        .contains(&format!("[@yukawa, {DAY} · {newest}]")));
    assert!(!fs::read_to_string(vault.join("wiki/orbit.md"))
        .unwrap()
        .contains("colib_revision:"));
    let check = |dashboard: colib::core::vault::DashboardData| {
        let activities = dashboard
            .earlier_days
            .iter()
            .find(|d| d.date == DAY)
            .unwrap();
        assert_eq!(
            activities
                .entries
                .iter()
                .filter(|it| it.member_id == "yukawa")
                .count(),
            1
        );
        assert_eq!(
            dashboard
                .activities
                .iter()
                .filter(|item| item.member_id == "yukawa")
                .count(),
            1
        );
        assert_eq!(dashboard.graph.nodes.len(), 1);
    };
    check(another.dashboard_overview().unwrap());
    check(rebuild_derived_files(vault, &another.db).unwrap());
    let stale = call(
        &another,
        &owner,
        "notes",
        json!({"action":"prepare","request":{"raw":req["raw"]}}),
    )
    .await;
    assert_eq!(stale["error_code"], "raw_revision_conflict");
    // A truly new note with the same title is not an implicit revision.
    let separate = archive(
        &another,
        &owner,
        json!({"raw":{"title":"orbit","content":"独立的新推导","note_date":DAY}}),
    )
    .await;
    assert_eq!(
        separate["raw_path"],
        "raw/yukawa/2020/2020-02-29-orbit-2.md"
    );
    assert_eq!(separate["raw_revision"], Value::Null);
}

#[tokio::test]
async fn wiki_reader_separates_uncited_middle_and_later_editions_from_sources() {
    let (_dir, s, owner, admin) = setup();
    let mut paths = vec![];
    for n in 1..=5 {
        let mut req =
            json!({"raw":{"title":"orbit","note_date":DAY, "content":format!("推导第 {n} 稿")}});
        if let Some(previous) = paths.last() {
            req["raw"]["revision_of"] = json!(previous);
        }
        if n == 4 {
            req["wiki_updates"] = json!([page("# 轨道\n\n{{colib:raw-citation}}")]);
        }
        let saved = archive(&s, &owner, req).await;
        paths.push(
            saved["raw_path"]
                .as_str()
                .expect("new raw edition")
                .to_owned(),
        );
    }
    let vault = &s.config.vault_dir;
    let before = fs::read(vault.join("wiki/orbit.md")).unwrap();
    let view = s
        .inspect_note_on_demand(&admin, Some("orbit"), None, false)
        .unwrap();
    assert_eq!(view.raw_sources.len(), 3);
    assert_eq!(view.raw_sources[0].path, paths[3]);
    assert_eq!(
        view.raw_history.iter().map(|v| &v.path).collect::<Vec<_>>(),
        vec![&paths[4], &paths[1]]
    );
    let view = call(
        &s,
        &admin,
        "dashboard",
        json!({"view":"note","target":paths[1]}),
    )
    .await;
    assert_eq!(view["preferred_raw"], paths[1], "{view}");
    assert_eq!(view["raw_sources"].as_array().unwrap().len(), 5);
    assert_eq!(view["raw_sources"][0]["path"], paths[4]);
    assert!(view.get("raw_history").is_none());
    let reader = call(
        &s,
        &admin,
        "read",
        json!({"targets":["orbit"],"with_sources":true}),
    )
    .await;
    let sources = reader["items"][0]["sources"].as_array().unwrap();
    assert_eq!(sources.len(), 3);
    for index in [1, 4] {
        assert!(!sources.iter().any(|v| v["path"] == paths[index]));
    }
    assert_eq!(fs::read(vault.join("wiki/orbit.md")).unwrap(), before);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn concurrent_devices_get_one_successor_only_and_other_members_cannot_revise() {
    let (_temp, s, owner, admin) = setup();
    let base = archive(
        &s,
        &owner,
        json!({"raw":{"title":"field","content":"第一版","note_date":DAY}}),
    )
    .await;
    let root = base["raw_path"].as_str().unwrap();
    let revision = |content: &str| {
        json!({"raw":{"title":"field","revision_of":root,"content":content},
        "wiki_updates":[page("# 场的两种推导\n\n{{colib:raw-citation}}")]})
    };
    let start = s.db.revisions().unwrap();
    let denied = call(&s, &admin, "commit", revision("别人的原稿")).await;
    assert_eq!(denied["error_code"], "permission_denied");
    for mut invalid in [
        json!({"raw":{"title":"field","content":"另一份","revision_of":"raw/yukawa/2020/../../../.git/config"}}),
        json!({"raw":{"title":"field","content":"另一份","revision_of":"raw/yukawa/2020/2020-01-01-gone.md"}}),
        json!({"raw":{"title":"field","content":"另一份","revision_of":root,"note_date":"2021-02-28"}}),
        json!({"raw":{"title":"field","content":"另一份"},"revision_of":root}),
        json!({"raw":{"title":"field","content":"另一份","revision_of":null}}),
    ] {
        invalid["wiki_updates"] = json!([page("# 核对推导")]);
        let res = call(&s, &owner, "commit", invalid).await;
        assert!(res["error_code"].is_string(), "{res}");
    }
    assert_eq!(s.db.revisions().unwrap(), start);
    let (a, b) = tokio::join!(
        call(&s, &owner, "commit", revision("Mac 稿")),
        call(&s, &owner, "commit", revision("Windows 稿"))
    );
    let results = [a, b];
    assert_eq!(
        results.iter().filter(|v| v["raw_path"].is_string()).count(),
        1,
        "{results:?}"
    );
    assert_eq!(
        results
            .iter()
            .filter(|v| v["error_code"] == "raw_revision_conflict")
            .count(),
        1
    );
    let reader = s
        .inspect_note_on_demand(&owner, Some(root), None, false)
        .unwrap();
    assert_eq!(reader.polished.as_ref().unwrap().title, "场的两种推导");
    assert_eq!(reader.raw_sources.len(), 2);
    assert_eq!(reader.raw_sources[0].path, root);
    assert_eq!(reader.raw_sources[1].revision.as_ref().unwrap().number, 2);
    let dash = s.dashboard_overview().unwrap();
    assert_eq!(dash.activities.len(), 1);
    assert_eq!(dash.activities[0].date, DAY);
}

#[tokio::test]
async fn handwriting_requires_human_confirmation_and_no_unresolved_marks() {
    let (_temp, s, owner, _) = setup();
    let before = s.db.revisions().unwrap();
    let mut request = json!({"raw":{"kind":"handwritten","title":"手写电势","content":"$V=⟦待核：正负号⟧ q/r$","note_date":DAY},
        "wiki_updates":[page("# 电势\n\n已核对推导 {{colib:raw-citation}}")]});
    let denied = call(&s, &owner, "commit", request.clone()).await;
    assert_eq!(denied["error_code"], "transcription_unconfirmed");
    request["raw"]["transcription_confirmed"] = json!(true);
    let pending = call(&s, &owner, "commit", request.clone()).await;
    assert_eq!(pending["error_code"], "transcription_unresolved");
    assert_eq!(before, s.db.revisions().unwrap());
    assert!(!s.config.vault_dir.join("wiki/orbit.md").exists());
    request["raw"]["content"] = json!("# 电势\n\n$V=-q/r$");
    let ok = call(&s, &owner, "commit", request).await;
    let path = ok["raw_path"].as_str().unwrap();
    let note = call(&s, &owner, "read", json!({"targets":[path]})).await;
    assert_eq!(note["items"][0]["tags"], json!(["handwritten"]));
    assert_eq!(note["items"][0]["markdown"], "# 电势\n\n$V=-q/r$");
    let revise = json!({"raw":{"title":"手写电势","content":"第二次转写","revision_of":path},
        "wiki_updates":[{"slug":"potential","tags":["电势","手写","推导","第二稿"],
            "markdown_body":"# 电势的另一种推导\n\n{{colib:raw-citation}}"}]});
    assert_eq!(
        call(&s, &owner, "commit", revise.clone()).await["error_code"],
        "transcription_unconfirmed"
    );
    let mut revised = revise;
    revised["raw"]["kind"] = json!("note");
    assert_eq!(
        call(&s, &owner, "commit", revised.clone()).await["error_code"],
        "transcription_unconfirmed"
    );
    revised["raw"]["transcription_confirmed"] = json!(true);
    let saved = call(&s, &owner, "commit", revised).await;
    let result = call(&s, &owner, "read", json!({"targets":[saved["raw_path"]]})).await;
    assert_eq!(result["items"][0]["tags"], json!(["handwritten"]));
    assert_eq!(result["items"][0]["raw_revision"]["number"], 2);
}

#[tokio::test]
async fn upload_guide_scopes_local_receipts_by_server_and_account_without_tokens() {
    let (_temp, original, owner, admin) = setup();
    let args = json!({"view":"guide", "section":"upload"});
    let first = call(&original, &owner, "locate", args.clone()).await;
    let scope = first["import_scope"].as_str().unwrap();
    assert!(scope.starts_with("yukawa."));
    assert_eq!(scope.len(), "yukawa.".len() + 24);
    assert_eq!(first, call(&original, &owner, "locate", args.clone()).await);
    let different_account = call(&original, &admin, "locate", args.clone()).await;
    assert_ne!(different_account["import_scope"], scope);
    let mut config = original.config.as_ref().clone();
    config.public_url = "https://other.example.invalid".into();
    let another = CoreService::new(
        Arc::new(config),
        original.db.clone(),
        Arc::new(PromptStore::embedded()),
    );
    let different_server = call(&another, &owner, "locate", args).await;
    assert_ne!(different_server["import_scope"], scope);
    assert!(!first.to_string().contains(&owner.token_hash));
}

#[tokio::test]
async fn multipart_upload_checks_handwriting_and_keeps_previous_versions() {
    let (_temp, service, _, _) = setup();
    let (tester, token) = create_member(&service.db, "test", "Test", false, None).unwrap();
    let app = colib::adapters::http::build_router(service.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/api/upload", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let post = |body: &str, fields: &[(&str, &str)]| {
        let mut form = format!("--Hand\r\nContent-Disposition: form-data; name=\"file\"; filename=\"orbit.md\"\r\nContent-Type: text/markdown\r\n\r\n{body}\r\n");
        for (name, value) in fields {
            form.push_str(&format!(
                "--Hand\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            ));
        }
        form.push_str("--Hand--\r\n");
        client
            .post(&url)
            .bearer_auth(&token)
            .header("Content-Type", "multipart/form-data; boundary=Hand")
            .body(form)
            .send()
    };
    let mut fields = vec![("kind", "handwritten"), ("note_date", DAY)];
    assert_eq!(post("# 转写", &fields).await.unwrap().status(), 400);
    fields.push(("transcription_confirmed", "true"));
    assert_eq!(
        post("⟦待核：第 1 页⟧", &fields).await.unwrap().status(),
        400
    );
    let first = post("# 已核稿", &fields).await.unwrap();
    assert_eq!(first.status(), 202);
    let receipt: Value = first.json().await.unwrap();
    let view = common::finish_upload(&service, &tester, &receipt, "orbit").await;
    let parent = view["impact"]["raw_path"].as_str().unwrap();
    let original = fs::read(service.config.vault_dir.join(parent)).unwrap();
    for mut duplicate in [
        vec![("revision_of", parent), ("revision_of", parent)],
        vec![("transcription_confirmed", "false")],
    ] {
        duplicate.extend(fields.iter().copied());
        assert_eq!(post("# 误传", &duplicate).await.unwrap().status(), 400);
    }
    let newer = post(
        "# 订正\n\n$V=-q/r$",
        &[("revision_of", parent), ("transcription_confirmed", "true")],
    )
    .await
    .unwrap();
    assert_eq!(newer.status(), 202);
    let saved: Value = newer.json().await.unwrap();
    assert_eq!(saved["note_date"], DAY);
    let v2 = common::finish_upload(&service, &tester, &saved, "orbit-correction").await;
    assert_eq!(v2["request"]["raw"]["revision_of"], parent);
    assert_eq!(v2["impact"]["version"], 2);
    assert_eq!(v2["impact"]["kind"], "handwritten");
    assert_eq!(
        fs::read(service.config.vault_dir.join(parent)).unwrap(),
        original
    );
    assert_eq!(service.dashboard_overview().unwrap().activities.len(), 1);
    server.abort();
}
