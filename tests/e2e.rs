mod common;
use base64::Engine;
use colib::adapters::client_pack::{
    export_client_pack, export_client_pack_with_options, LocalStdioSpec,
};
use colib::adapters::http::build_router;
use colib::adapters::mcp_stdio::process_stdio_line;
use colib::adapters::ui::render_github_pages_html;
use colib::core::auth::{authenticate_bearer, create_member};
use colib::core::config::AppConfig;
use colib::core::db::{Db, WikiNodeInput};
use colib::core::git;
use colib::core::pdf::{inspect_pdf, slice_pdf_pages};
use colib::core::search::{find_study_peers, sync_wiki_index};
use colib::core::service::CoreService;
use colib::core::vault::{
    count_distinct_members, init_vault, migrate_flat_wiki, rebuild_derived_files, HeatmapEntry,
};
use colib::prompts::PromptStore;
use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, Stream};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tempfile::TempDir;

/// Helper: synthesize a valid multi-page PDF on disk using `lopdf`
fn create_sample_pdf(path: &Path, page_count: u32, title: &str) {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let font_id = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
    });
    let resources_id = doc.add_object(dictionary! {
        "Font" => dictionary! { "F1" => font_id },
    });

    let mut kids = Vec::new();
    for i in 1..=page_count {
        let content = Content {
            operations: vec![
                Operation::new("BT", vec![]),
                Operation::new("Tf", vec!["F1".into(), 12.into()]),
                Operation::new("Td", vec![50.into(), 720.into()]),
                Operation::new(
                    "Tj",
                    vec![Object::string_literal(format!("Page {i} of {title}"))],
                ),
                Operation::new("ET", vec![]),
            ],
        };
        let content_id = doc.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "Contents" => content_id,
            "Resources" => resources_id,
        });
        kids.push(page_id.into());
    }

    let pages = dictionary! {
        "Type" => "Pages",
        "Kids" => kids,
        "Count" => page_count as i64,
        "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
    };
    doc.objects.insert(pages_id, Object::Dictionary(pages));

    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    let info_id = doc.add_object(dictionary! {
        "Title" => Object::string_literal(title),
    });
    doc.trailer.set("Root", catalog_id);
    doc.trailer.set("Info", info_id);
    doc.save(path).unwrap();
}

#[tokio::test]
async fn test_auth_tokens_and_revocation() {
    let db = Db::open_in_memory().unwrap();
    let (admin_rec, admin_tok) = create_member(&db, "conway", "Conway", true, None).unwrap();
    let (xavier_rec, xavier_tok) = create_member(&db, "xavier", "Xavier", false, None).unwrap();

    assert_eq!(admin_rec.role, "admin");
    assert_eq!(xavier_rec.role, "member");
    assert_ne!(admin_rec.token_hash, admin_tok);

    let auth_admin = authenticate_bearer(&db, Some(&format!("Bearer {admin_tok}"))).unwrap();
    assert_eq!(auth_admin.unwrap().id, "conway");

    let auth_wrong = authenticate_bearer(&db, Some("Bearer clb_xavier_wrong")).unwrap();
    assert!(auth_wrong.is_none());

    assert!(db.revoke_member("xavier").unwrap());
    let auth_revoked = authenticate_bearer(&db, Some(&format!("Bearer {xavier_tok}"))).unwrap();
    assert!(auth_revoked.is_none());
}

#[test]
fn test_source_metadata_matches_full_read_for_legacy_and_long_notes() {
    use colib::core::vault::{read_raw_note_on_demand, read_raw_source_meta};
    let tmp = TempDir::new().unwrap();
    let path = "raw/yukawa/2026/2026-12-14-notes.md";
    let file = tmp.path().join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    for text in [
        format!(
            "\u{feff}---\r\n# YAML comment\r\nupdated: '2026-12-14'\r\n---\r\n\r\n# 推导\r\n{}",
            "电势".repeat(20000)
        ),
        format!("{}\n# 正文后面的标题\n", "计算步骤".repeat(4000)),
        "---\ntitle: 旧讲义\n---\n没有标题行".to_string(),
        "没有元数据".to_string(),
    ] {
        fs::write(&file, text).unwrap();
        let meta = read_raw_source_meta(tmp.path(), path, None, "main");
        let full = read_raw_note_on_demand(tmp.path(), path, None, "main").unwrap();
        assert_eq!(meta.title, full.title);
        assert_eq!(meta.updated, full.updated);
        assert_eq!(meta.member_id, "yukawa");
    }
}

#[test]
fn test_wiki_only_reindex_and_unicode_search() {
    let tmp = TempDir::new().unwrap();
    let db = Db::open_in_memory().unwrap();
    let vault = tmp.path().join("vault");
    fs::create_dir_all(vault.join("wiki")).unwrap();
    let source = vault.join("wiki/field.md");
    let body = format!(
        "# MÉTHODE\n\n{}边界条件\n\n{}",
        "实验记录".repeat(100),
        "推导".repeat(200)
    );
    fs::write(&source, &body).unwrap();
    rebuild_derived_files(&vault, &db).unwrap();
    assert!(vault.join("library/SHELF.md").is_file());
    assert_eq!(fs::read_to_string(source).unwrap(), body);
    let result = db
        .search_wiki_terms(&["边界".into(), "méthode".into(), "条件".into()], 8)
        .unwrap();
    assert_eq!(result.len(), 1);
    let text = &result[0].snippet;
    assert!(text.starts_with('…') && text.contains("边界条件") && text.ends_with('…'));
    assert_eq!(text.chars().count(), 222);
    let title_hit = db.search_wiki_terms(&["méthode".into()], 8).unwrap();
    assert!(title_hit[0].score >= 7.0);
    assert!(title_hit[0].snippet.starts_with("# MÉTHODE"));
}

#[test]
fn test_sqlite_wiki_graph_index_locate_and_gaps() {
    let tmp = TempDir::new().unwrap();
    let vault_dir = tmp.path().join("vault");
    init_vault(&vault_dir).unwrap();

    // Put a decoy raw file with unique keyword to guarantee raw/ is NEVER indexed in wiki search
    fs::create_dir_all(vault_dir.join("raw").join("xavier").join("2026")).unwrap();
    fs::write(
        vault_dir
            .join("raw")
            .join("xavier")
            .join("2026")
            .join("2026-12-15-secret.md"),
        "# Raw Secret\n\nNEVER_INDEX_RAW_TOKEN_991\n",
    )
    .unwrap();

    fs::write(
        vault_dir.join("wiki").join("gauss-law.md"),
        "---\ntags:\n  - 高斯定理\n  - gauss law\n  - divergence\nlinks:\n  - electric-potential\n  - helmholtz-theorem\nsources:\n  - raw/xavier/2026/2026-12-15-secret.md\nupdated: '2026-12-15'\n---\n\n# Gauss' Law\n\nIntegral and differential form: div E = rho / eps0.\n",
    )
    .unwrap();
    fs::write(
        vault_dir.join("wiki").join("electric-potential.md"),
        "---\ntags:\n  - 电势\n  - potential\n  - 旋度\nlinks:\n  - gauss-law\nupdated: '2026-12-15'\n---\n\n# 电势与柱坐标旋度\n\n柱坐标下旋度 z 分量包含 1/s 因子。\n",
    )
    .unwrap();

    let db = Db::open_in_memory().unwrap();
    let indexed = sync_wiki_index(&vault_dir, &db).unwrap();
    assert_eq!(indexed, 2);

    // Ensure raw/ keyword NEVER hits wiki search
    let raw_hits = db
        .search_wiki_terms(&["NEVER_INDEX_RAW_TOKEN_991".to_string()], 5)
        .unwrap();
    assert!(raw_hits.is_empty(), "raw/ content must never be indexed");

    // Tag + English FTS5 hit + 1-hop links & backlinks
    let en_hits = db
        .search_wiki_terms(&["Gauss divergence".to_string(), "高斯定理".to_string()], 5)
        .unwrap();
    assert!(!en_hits.is_empty());
    assert_eq!(en_hits[0].slug, "gauss-law");
    assert!(en_hits[0].links.contains(&"electric-potential".to_string()));
    assert!(en_hits[0]
        .backlinks
        .contains(&"electric-potential".to_string()));

    assert_eq!(
        db.get_wiki_neighbors("GAUSS-LAW").unwrap(),
        (en_hits[0].links.clone(), en_hits[0].backlinks.clone())
    );
    // Long queries can contain a complete tag. Short queries only match in the other direction.
    let embedded = db.search_wiki_terms(&["前缀旋度后缀".into()], 5).unwrap();
    assert_eq!(embedded[0].slug, "electric-potential");
    assert_eq!(embedded[0].score, 4.5);
    let exact = db.search_wiki_terms(&["POTENTIAL".into()], 5).unwrap();
    assert_eq!(exact[0].slug, "electric-potential");
    assert!(exact[0].score >= 8.0);

    // Short 2-char CJK query hit
    let cjk_short = db.search_wiki_terms(&["旋度".to_string()], 5).unwrap();
    assert!(!cjk_short.is_empty());
    assert_eq!(cjk_short[0].slug, "electric-potential");

    // 4-char CJK trigram hit
    let cjk_tri = db
        .search_wiki_terms(&["柱坐标旋度".to_string()], 5)
        .unwrap();
    assert!(!cjk_tri.is_empty());
    assert_eq!(cjk_tri[0].slug, "electric-potential");

    // Pure-logic gap detection: helmholtz-theorem is linked by gauss-law but has no file yet
    let gaps = db.find_wiki_gaps().unwrap();
    assert_eq!(gaps.len(), 1);
    assert_eq!(gaps[0].slug, "helmholtz-theorem");
    assert_eq!(gaps[0].referenced_by, vec!["gauss-law".to_string()]);

    // Direct replace_wiki_graph_index check with contributors derivation
    db.replace_wiki_graph_index(&[WikiNodeInput {
        slug: "test-node".to_string(),
        path: "wiki/test-node.md".to_string(),
        title: "Test".to_string(),
        tags: vec!["tag1".to_string()],
        links: vec![],
        sources: vec![],
        citations: vec![],
        contributors: vec!["conway".to_string()],
        updated: "2026-12-15".to_string(),
        body: "# Test".to_string(),
        content_hash: "h".to_string(),
    }])
    .unwrap();
    assert_eq!(db.list_wiki_directory().unwrap().len(), 1);
    assert!(colib::core::search::find_study_peers(&vault_dir, &db, None, i64::MAX).is_err());
}

#[test]
fn startup_reindex_preserves_unchanged_graph_and_repairs_missing_snapshots() {
    let tmp = TempDir::new().unwrap();
    let vault = tmp.path().join("vault");
    init_vault(&vault).unwrap();
    let graph = vault.join("graph.json");
    let page = vault.join("wiki/orbit.md");
    let reindex = || {
        let db = Db::open_in_memory().unwrap();
        rebuild_derived_files(&vault, &db).unwrap();
        assert_eq!(db.has_wiki_nodes().unwrap(), page.exists());
        fs::read(&graph).unwrap()
    };
    let empty = reindex();
    assert_eq!(reindex(), empty);
    fs::write(&page, "# 轨道\n初稿").unwrap();
    let mut first: serde_json::Value = serde_json::from_slice(&reindex()).unwrap();
    first["generated_at"] = serde_json::json!("2020-01-01T00:00:00Z");
    let prior = serde_json::to_vec(&first).unwrap();
    fs::write(&graph, &prior).unwrap();
    assert_eq!(reindex(), prior);
    fs::write(&page, "# 轨道\n修订稿").unwrap();
    let changed: serde_json::Value = serde_json::from_slice(&reindex()).unwrap();
    assert_ne!(changed["generated_at"], first["generated_at"]);
    assert_eq!(changed["nodes"][0]["revision"], 2);
    fs::write(&graph, b"{").unwrap();
    let repaired = reindex();
    assert_eq!(reindex(), repaired);
    fs::remove_file(&graph).unwrap();
    assert!(!reindex().is_empty());
    fs::remove_file(&page).unwrap();
    let cleared: serde_json::Value = serde_json::from_slice(&reindex()).unwrap();
    assert_eq!(cleared["nodes"], serde_json::json!([]));
}

#[test]
fn restart_across_midnight_refreshes_live_receipts_without_touching_git() {
    let tmp = TempDir::new().unwrap();
    let vault = tmp.path();
    init_vault(vault).unwrap();
    let db = Db::open_in_memory().unwrap();
    let old = rebuild_derived_files(vault, &db).unwrap();
    let path = vault.join("dashboard-data.json");
    let mut tracked = serde_json::to_value(&old).unwrap();
    let day = chrono::NaiveDate::parse_from_str(&old.today, "%Y-%m-%d").unwrap();
    tracked["today"] = json!(day.pred_opt().unwrap().to_string());
    let window = tracked["heatmap"].as_array_mut().unwrap();
    window.pop();
    window.insert(
        0,
        json!({"date": (day - chrono::Duration::days(252)).to_string(), "entries":[]}),
    );
    tracked["latest_receipt"] =
        json!({"commit_hash":"abcd123", "member_id":"conway","text":"旧回执","reverted":false});
    let bytes = serde_json::to_vec(&tracked).unwrap();
    fs::write(&path, &bytes).unwrap();
    let live = rebuild_derived_files(vault, &db).unwrap();
    assert_eq!(live, old);
    assert_eq!(fs::read(&path).unwrap(), bytes);
    // A genuine source change still refreshes the persisted projection.
    let raw = vault.join("raw/conway/2023/2023-01-01-study.md");
    fs::create_dir_all(raw.parent().unwrap()).unwrap();
    fs::write(&raw, "# Study").unwrap();
    let fresh = rebuild_derived_files(vault, &db).unwrap();
    assert_eq!(fresh.activities.len(), 1);
    assert_ne!(fs::read(&path).unwrap(), bytes);
    fs::write(&path, b"{").unwrap();
    assert_eq!(rebuild_derived_files(vault, &db).unwrap(), fresh);
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap()["today"],
        json!(fresh.today)
    );
}

#[test]
fn dashboard_uses_wiki_edits_not_source_age_and_preserves_same_day_order() {
    let tmp = TempDir::new().unwrap();
    let vault = tmp.path().join("vault");
    init_vault(&vault).unwrap();
    let db = Db::open_in_memory().unwrap();
    let write = |slug: &str, day: &str, text: &str| {
        fs::write(
            vault.join(format!("wiki/{slug}.md")),
            format!("---\nupdated: \"{day}\"\nsources: [raw/xavier/2020/2020-01-01-old.md]\n---\n# {slug}\n{text}\n[[field]]"),
        )
        .unwrap()
    };
    let snapshot = |db: &Db| {
        rebuild_derived_files(&vault, db)
            .unwrap()
            .graph
            .nodes
            .into_iter()
            .map(|n| (n.slug.clone().unwrap(), n))
            .collect::<std::collections::HashMap<_, _>>()
    };
    write("first", "2026-12-17", "初版");
    let first = snapshot(&db);
    assert_eq!(first["first"].created_at.as_deref(), Some("2020-01-01"));
    assert_eq!(first["first"].updated_at.as_deref(), Some("2026-12-17"));
    write("second", "2026-12-17", "新笔记");
    let second = snapshot(&db);
    assert!(second["second"].revision > second["first"].revision);
    assert_eq!(second["field"].revision, second["second"].revision);
    write("first", "2026-12-17", "再版");
    let edited = snapshot(&db);
    assert!(edited["first"].revision > edited["second"].revision);
    assert_eq!(edited["first"].revision, edited["field"].revision);
    write("older", "2025-04-01", "较早的引用");
    let restored = snapshot(&Db::open_in_memory().unwrap());
    assert_eq!(restored["first"].revision, edited["first"].revision);
    assert_eq!(restored["second"].revision, second["second"].revision);
    assert_eq!(restored["field"].revision, edited["first"].revision);
    assert_eq!(restored["field"].updated_at.as_deref(), Some("2026-12-17"));
}

#[test]
fn test_dashboard_gap_aliases_preserve_links_and_replace_with_real_title() {
    let tmp = TempDir::new().unwrap();
    let vault = tmp.path().join("vault");
    init_vault(&vault).unwrap();
    let db = Db::open_in_memory().unwrap();
    let write = |slug: &str, body: &str| {
        fs::write(vault.join("wiki").join(format!("{slug}.md")), body).unwrap()
    };
    write("b", "# 乙\n\n[[green-function|格林核]]");
    write("a", "# 甲\n\n[[wiki/green-function.md#定义|格林函数]] 和 [[green-function|另一说法]]。\n[[open-problem]] 与 [[other|多行\n文字]]");
    let dash = rebuild_derived_files(&vault, &db).unwrap();
    let label = |id: &str| dash.graph.nodes.iter().find(|n| n.id == id).unwrap();
    let gap = label("gap:green-function");
    assert_eq!(gap.slug.as_deref(), Some("green-function"));
    assert_eq!(gap.label, "格林函数");
    assert!(gap.path.is_none());
    assert_eq!(gap.meta.as_deref(), Some("被 2 篇引用"));
    assert_eq!(label("gap:open-problem").label, "open-problem");
    assert_eq!(label("gap:other").label, "other");
    assert_eq!(
        dash.graph
            .edges
            .iter()
            .filter(|e| e.target == gap.id)
            .count(),
        2
    );

    write("green-function", "# 边值问题中的格林函数");
    let updated = rebuild_derived_files(&vault, &db).unwrap();
    assert!(!updated.graph.nodes.iter().any(|n| n.id == gap.id));
    assert!(updated
        .graph
        .nodes
        .iter()
        .any(|n| { n.label == "边值问题中的格林函数" && n.kind == "concept" }));
}

#[test]
fn test_graph_titles_and_legacy_paths_resolve_to_the_same_indexed_slug() {
    let tmp = TempDir::new().unwrap();
    let vault = tmp.path().join("vault");
    init_vault(&vault).unwrap();
    let db = Db::open_in_memory().unwrap();
    let first = "# 电势\n\n[[高斯定律]]、[[wiki/Gauss-Law.md#应用|通量]]、[[old/gauss-law]]，参见 [[电势]]。\n[[wiki/INDEX.md]] 和 [[missing|空缺]]。";
    fs::write(vault.join("wiki/potential.md"), first).unwrap();
    fs::write(vault.join("wiki/gauss-law.md"), "# 高斯定律").unwrap();

    let dash = rebuild_derived_files(&vault, &db).unwrap();
    let gaps = db.find_wiki_gaps().unwrap();
    assert_eq!(gaps.len(), 1);
    assert_eq!(gaps[0].slug, "missing");
    assert_eq!(
        db.get_wiki_neighbors("potential").unwrap().0,
        ["gauss-law", "missing"]
    );
    assert_eq!(db.get_wiki_neighbors("gauss-law").unwrap().1, ["potential"]);
    assert_eq!(dash.graph.edges.len(), 2);
    let graph: Value =
        serde_json::from_slice(&fs::read(vault.join("graph.json")).unwrap()).unwrap();
    assert_eq!(graph["nodes"][0]["backlinks"], json!(["wiki/potential.md"]));
    assert_eq!(
        fs::read_to_string(vault.join("wiki/potential.md")).unwrap(),
        first
    );
}

#[test]
fn test_graph_section_links_keep_books_and_subsections_distinct() {
    let tmp = TempDir::new().unwrap();
    let vault = tmp.path().join("vault");
    init_vault(&vault).unwrap();
    let db = Db::open_in_memory().unwrap();
    for (slug, citation) in [
        ("a", "《Griffiths 4e》§1.4.2, p.41"),
        ("b", "《另一部教材》§1.4.2, p.41"),
        ("c", "《Griffiths 4e》§1.4.3, p.42"),
        ("d", "《GRIFFITHS 4e》 § 1.4.2, p.43"),
        ("e", "《Griffiths 4e》§1.4, p.40"),
        ("f", "§1.4.2, p.44"),
        ("g", "§1.4.2, p.45"),
    ] {
        fs::write(
            vault.join("wiki").join(format!("{slug}.md")),
            format!("---\ncitations:\n- '{citation}'\n---\n\n# {slug}\n"),
        )
        .unwrap();
    }
    // Legacy notes can have a list citation in the body only.
    fs::write(
        vault.join("wiki/h.md"),
        "# 补充\n\n- [《另一部教材》§1.4.2, p.47]\n",
    )
    .unwrap();
    let dashboard = rebuild_derived_files(&vault, &db).unwrap();
    let mut links: Vec<_> = dashboard
        .graph
        .edges
        .iter()
        .filter(|e| e.kind == "section")
        .map(|e| (e.source.as_str(), e.target.as_str()))
        .collect();
    links.sort();
    assert_eq!(
        links,
        vec![
            ("concept:wiki/a.md", "concept:wiki/d.md"),
            ("concept:wiki/b.md", "concept:wiki/h.md"),
        ]
    );
}

#[test]
fn test_lopdf_inspect_and_slice_pages() {
    let tmp = TempDir::new().unwrap();
    let pdf_path = tmp.path().join("sample.pdf");
    create_sample_pdf(&pdf_path, 5, "Sample Physics Notes");

    let info = inspect_pdf(&pdf_path, "fallback").unwrap();
    assert_eq!(info.page_count, 5);
    assert_eq!(info.title, "Sample Physics Notes");
    assert!(info.chapters.is_empty());

    let sliced_bytes = slice_pdf_pages(&pdf_path, 2, 3).unwrap();
    let sliced_doc = Document::load_mem(&sliced_bytes).unwrap();
    assert_eq!(sliced_doc.get_pages().len(), 2);
}

#[tokio::test]
async fn test_full_e2e_locate_read_commit_focus_on_demand_pdf_revert_lint() {
    let tmp = TempDir::new().unwrap();
    let data_dir = tmp.path().join("data");
    let mut cfg = AppConfig::for_test(data_dir.clone());
    cfg.git_remote = Some("git@github.com:telingc/CoVault.git".to_string());
    cfg.git_auto_push = false;

    init_vault(&cfg.vault_dir).unwrap();
    git::ensure_repo(&cfg.vault_dir, &cfg.git_branch, cfg.git_remote.as_deref()).unwrap();
    let _ = git::commit_all(&cfg.vault_dir, "chore: init vault").unwrap();

    let db = Db::open(&cfg.db_path).unwrap();
    let (_, admin_tok) = create_member(&db, "conway", "Conway", true, None).unwrap();
    let (_, xavier_tok) = create_member(&db, "xavier", "Xavier", false, None).unwrap();

    let config = Arc::new(cfg);
    let prompts = Arc::new(PromptStore::new(Some(config.prompts_dir.clone())));
    let service = CoreService::new(config.clone(), db.clone(), prompts);
    let router = build_router(service);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base = format!("http://{addr}");
    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });

    let client = reqwest::Client::builder().no_proxy().build().unwrap();

    // 1. Health & Unauthorized rejection
    let health = client.get(format!("{base}/health")).send().await.unwrap();
    assert_eq!(health.status(), 200);
    let unauth = client
        .post(format!("{base}/mcp"))
        .json(&json!({"jsonrpc":"2.0","id":1,"method":"initialize"}))
        .send()
        .await
        .unwrap();
    assert_eq!(unauth.status(), 401);
    let unauth = client
        .post(format!("{base}/mcp"))
        .header("Content-Type", "application/json")
        .body("invalid json")
        .send()
        .await
        .unwrap();
    assert_eq!(
        unauth.status(),
        401,
        "authenticate before parsing a request"
    );

    // 2. MCP initialize & tools/list check (administrators also have admin and app_invite)
    let init_raw = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&xavier_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": "2025-06-18" }
        }))
        .send()
        .await
        .unwrap();
    assert!(init_raw.headers().get("mcp-session-id").is_some());
    let init_resp: Value = init_raw.json().await.unwrap();
    assert_eq!(init_resp["result"]["serverInfo"]["name"], "colib");
    assert_eq!(init_resp["result"]["protocolVersion"], "2025-06-18");

    let batch_resp: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&xavier_tok)
        .json(&json!([
            {"jsonrpc": "2.0", "id": 20, "method": "ping"},
            {"jsonrpc": "2.0", "id": 21, "method": "tools/list"},
            {"jsonrpc": "2.0", "id": 22, "method": "resources/list"}
        ]))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let icons = &batch_resp[2]["result"]["resources"][0]["icons"];
    assert_eq!(icons.as_array().unwrap().len(), 2);
    let tools_art: Value =
        serde_json::from_str(include_str!("../web/dist/tool-icons.json")).unwrap();
    for (idx, theme) in ["light", "dark"].iter().enumerate() {
        let svg = tools_art["dashboard"][*theme].as_str().unwrap();
        assert!(svg.contains("lucide-book-open") && svg.contains("fill=\"none\""));
        assert_eq!(icons[idx]["theme"], *theme);
        assert_eq!(icons[idx]["mimeType"], "image/svg+xml");
        let encoded = icons[idx]["src"]
            .as_str()
            .unwrap()
            .strip_prefix("data:image/svg+xml;base64,")
            .unwrap();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .unwrap();
        assert_eq!(bytes, svg.as_bytes());
    }
    for tool in batch_resp[1]["result"]["tools"].as_array().unwrap() {
        let name = tool["name"].as_str().unwrap();
        if !name.starts_with("app_") {
            for (index, theme) in ["light", "dark"].iter().enumerate() {
                let icon = &tool["icons"][index];
                assert_eq!(icon["theme"], *theme);
                let svg = base64::engine::general_purpose::STANDARD
                    .decode(
                        icon["src"]
                            .as_str()
                            .unwrap()
                            .strip_prefix("data:image/svg+xml;base64,")
                            .unwrap(),
                    )
                    .unwrap();
                assert_eq!(svg, tools_art[name][*theme].as_str().unwrap().as_bytes());
                let svg = String::from_utf8(svg).unwrap();
                let color = match (name, *theme) {
                    ("explore", "light") => "#474849",
                    ("dashboard", "light") => "#797B7D",
                    ("explore" | "dashboard", _) => "#D0D0D0",
                    (_, "light") => "#8E8F90",
                    _ => "#A0A0A0",
                };
                assert!(svg.contains(color) && svg.contains("fill=\"none\""));
                if matches!(name, "dashboard" | "explore") {
                    assert!(svg.contains("lucide-book-open"));
                }
            }
        }
    }
    assert_ne!(init_resp["result"]["serverInfo"]["icons"], *icons);
    let xavier_tools: Vec<&str> = batch_resp[1]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert_eq!(xavier_tools.len(), 18);
    for name in [
        "notifications",
        "app_sync",
        "app_seen",
        "app_upload",
        "app_devices",
        "app_notes",
    ] {
        assert!(xavier_tools.contains(&name));
    }
    assert!(xavier_tools.contains(&"locate"));
    assert!(xavier_tools.contains(&"read"));
    assert!(xavier_tools.contains(&"commit"));
    assert!(xavier_tools.contains(&"notes"));
    assert!(xavier_tools.contains(&"dashboard"));
    assert!(xavier_tools.contains(&"explore"));
    assert!(xavier_tools.contains(&"app_raw_note"));
    assert!(xavier_tools.contains(&"app_focus"));
    assert!(xavier_tools.contains(&"app_pdf_page"));
    assert!(xavier_tools.contains(&"app_open_bounty"));
    assert!(xavier_tools.contains(&"app_bounty"));
    assert!(xavier_tools.contains(&"app_revert"));
    assert!(!xavier_tools.contains(&"admin"));

    let admin_tools: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&admin_tok)
        .json(&json!({"jsonrpc":"2.0","id":3,"method":"tools/list"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(admin_tools["result"]["tools"].as_array().unwrap().len(), 20);
    assert!(!xavier_tools.contains(&"app_invite"));

    // Discovery belongs to one transport. Existing HTTP tabs still work.
    let paired: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&admin_tok)
        .header("X-CoLib-Board", "local")
        .json(&json!([
            {"jsonrpc":"2.0", "id":1, "method":"tools/list"},
            {"jsonrpc":"2.0", "id":2, "method":"resources/list"},
            {"jsonrpc":"2.0", "id":3, "method":"tools/call",
             "params":{"name":"dashboard","arguments":{"view":"notebook"}}}
        ]))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let direct = paired[0]["result"]["tools"].as_array().unwrap();
    assert!(direct.iter().any(|t| t["name"] == "notes"));
    assert!(direct.iter().any(|t| t["name"] == "admin"));
    assert!(direct.iter().all(|t| {
        let name = t["name"].as_str().unwrap();
        !name.starts_with("app_") && !matches!(name, "dashboard" | "explore")
    }));
    assert_eq!(paired[1]["result"]["resources"], json!([]));
    assert_eq!(paired[2]["result"]["structuredContent"]["mode"], "notebook");

    // 3. Commit raw + flat 5-field YAML wiki page + bounty as @xavier
    let long_body = format!(
        "# 柱坐标旋度推导\n\n为什么柱坐标下旋度 z 分量需要 1/s 因子？{}\n\n参见 [[gauss-law]] 与 [[stokes-theorem]]。",
        "由闭合回路 Stokes 定理取微小扇形微元 ds 与 s dphi 可得弧长修正项。".repeat(8)
    );
    let commit_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&xavier_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "commit",
                "arguments": {
                    "raw": {
                        "title": "柱坐标旋度推导笔记",
                        "kind": "question",
                        "content": "为什么柱坐标下旋度 z 分量需要 1/s 因子？这是原始手写推导过程。"
                    },
                    "wiki_updates": [{
                        "slug": "cylindrical-curl",
                        "tags": ["柱坐标旋度", "cylindrical curl", "1/s", "旋度"],
                        "links": ["gauss-law"],
                        "citations": ["《Griffiths 4e》§1.4.2, p.41"],
                        "markdown_body": long_body
                    }],
                    "bounty": {
                        "action": "open",
                        "title": "为什么柱坐标下旋度 z 分量需要 1/s 因子？",
                        "citation": "《Griffiths 4e》§1.4.2, p.41"
                    },
                    "log_summary": "整合柱坐标旋度"
                }
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(commit_res["result"]["isError"].is_null(), "{commit_res:?}");

    let sc = &commit_res["result"]["structuredContent"];
    let commit1 = sc["commit_hash"].as_str().unwrap().to_string();
    assert!(!commit1.is_empty());
    let raw_path = sc["raw_path"].as_str().unwrap().to_string();
    let raw_url = sc["raw_url"].as_str().unwrap().to_string();
    let wiki_sha1 = sc["wiki_pages"][0]["base_sha"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(raw_path.starts_with("raw/xavier/"));
    assert!(raw_url.starts_with("https://github.com/telingc/CoVault/blob/main/raw/xavier/"));
    assert_eq!(sc["bounty_id"], "Q-001");

    // Verify flat 5-field YAML on disk has NO title/contributors/type/summary
    let wiki_disk =
        fs::read_to_string(config.vault_dir.join("wiki").join("cylindrical-curl.md")).unwrap();
    assert!(wiki_disk.contains("tags:"));
    assert!(wiki_disk.contains("links:"));
    assert!(wiki_disk.contains("sources:"));
    assert!(wiki_disk.contains("citations:"));
    assert!(wiki_disk.contains("updated:"));
    assert!(!wiki_disk.contains("title:"));
    assert!(!wiki_disk.contains("contributors:"));

    // 4. Verify guardrails:
    // 4a. Optimistic lock rejection on wrong base_sha
    let conflict_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 41,
            "method": "tools/call",
            "params": {
                "name": "commit",
                "arguments": {
                    "wiki_updates": [{
                        "slug": "cylindrical-curl",
                        "tags": ["柱坐标旋度"],
                        "markdown_body": "# 柱坐标旋度推导\n\nupdated",
                        "base_sha": "wrong_sha"
                    }]
                }
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(conflict_res["result"]["isError"], true);
    assert!(conflict_res["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("conflict"));

    // 4b. Shrink guardrail rejection (>35% shrink on >300 char page)
    let shrink_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 42,
            "method": "tools/call",
            "params": {
                "name": "commit",
                "arguments": {
                    "wiki_updates": [{
                        "slug": "cylindrical-curl",
                        "tags": ["柱坐标旋度"],
                        "markdown_body": "# 柱坐标旋度推导\n\n...略...",
                        "base_sha": wiki_sha1
                    }]
                }
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(shrink_res["result"]["isError"], true);
    assert!(shrink_res["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("shrink guardrail"));

    // 4c. Broken source path rejection
    let bad_src_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 43,
            "method": "tools/call",
            "params": {
                "name": "commit",
                "arguments": {
                    "wiki_updates": [{
                        "slug": "new-page",
                        "tags": ["test", "source", "原稿", "来源"],
                        "sources": ["raw/nobody/missing.md"],
                        "markdown_body": "# New Page\n\ntext"
                    }]
                }
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(bad_src_res["result"]["isError"], true);

    // 4d. Successful co-authored merge update with valid base_sha
    let merge_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 44,
            "method": "tools/call",
            "params": {
                "name": "commit",
                "arguments": {
                    "raw": {
                        "title": "柱坐标旋度补充说明",
                        "content": "Conway 补充：可直接用矢量微分恒等式验证。"
                    },
                    "wiki_updates": [{
                        "slug": "cylindrical-curl",
                        "tags": ["柱坐标旋度", "cylindrical curl", "1/s", "旋度"],
                        "links": ["gauss-law"],
                        "sources": [raw_path.clone()],
                        "citations": ["《Griffiths 4e》§1.4.2, p.41"],
                        "markdown_body": format!("{long_body}\n\n## 补充推导\n- @conway 补充了正交曲线坐标尺度因子说明。"),
                        "base_sha": wiki_sha1
                    }]
                }
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(merge_res["result"]["isError"].is_null(), "{merge_res:?}");
    let merge_commit = merge_res["result"]["structuredContent"]["commit_hash"]
        .as_str()
        .unwrap()
        .to_string();
    let merge_raw_path = merge_res["result"]["structuredContent"]["raw_path"]
        .as_str()
        .unwrap()
        .to_string();

    // 5. Verify locate (directory + gaps, then search)
    let dir_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 50,
            "method": "tools/call",
            "params": { "name": "locate", "arguments": {} }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(dir_res["result"]["structuredContent"]["mode"], "directory");
    assert_eq!(
        dir_res["result"]["structuredContent"]["entries"][0]["slug"],
        "cylindrical-curl"
    );
    assert!(!dir_res["result"]["structuredContent"]["gaps"]
        .as_array()
        .unwrap()
        .is_empty());

    let search_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 51,
            "method": "tools/call",
            "params": { "name": "locate", "arguments": { "queries": ["柱坐标旋度", "1/s"] } }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        search_res["result"]["structuredContent"]["hits"][0]["slug"],
        "cylindrical-curl"
    );

    // 6. Verify read (with_sources=false vs true) + app_focus + on-demand dashboard(note) + app_raw_note
    let read_light: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 60,
            "method": "tools/call",
            "params": { "name": "read", "arguments": { "targets": ["cylindrical-curl"], "with_sources": false, "pin_to_panel": true } }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let read_item = &read_light["result"]["structuredContent"]["items"][0];
    assert_eq!(read_item["sources"].as_array().unwrap().len(), 2);
    assert!(read_item["sources"][0]["markdown"].is_null());
    assert!(read_item["sources"][0]["url"]
        .as_str()
        .unwrap()
        .contains("github.com/telingc/CoVault"));

    // Check app_focus sees updated rev when polled since_rev=0
    let focus_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 61,
            "method": "tools/call",
            "params": { "name": "app_focus", "arguments": { "since_rev": 0 } }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(focus_res["result"]["structuredContent"]["changed"], true);
    assert_eq!(
        focus_res["result"]["structuredContent"]["focus"]["target"],
        "wiki/cylindrical-curl.md"
    );

    // Check read with_sources=true includes raw markdown
    let read_full: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 62,
            "method": "tools/call",
            "params": { "name": "read", "arguments": { "targets": ["cylindrical-curl"], "with_sources": true } }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(
        read_full["result"]["structuredContent"]["items"][0]["sources"][0]["markdown"]
            .as_str()
            .unwrap()
            .contains("原始手写推导过程")
    );

    // Verify dashboard(view="note") returns metadata-only raw_sources (lazy!)
    let inspect_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 63,
            "method": "tools/call",
            "params": { "name": "dashboard", "arguments": { "view": "note", "target": "cylindrical-curl" } }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let insp_sc = &inspect_res["result"]["structuredContent"];
    assert_eq!(insp_sc["mode"], "note");
    assert_eq!(insp_sc["polished"]["path"], "wiki/cylindrical-curl.md");
    assert_eq!(insp_sc["raw_sources"].as_array().unwrap().len(), 2);
    assert!(insp_sc["raw_sources"][0]["markdown"].is_null());

    // Lazy fetch raw note on demand via app_raw_note
    let raw_lazy: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 64,
            "method": "tools/call",
            "params": { "name": "app_raw_note", "arguments": { "path": &raw_path } }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(raw_lazy["result"]["structuredContent"]["markdown"]
        .as_str()
        .unwrap()
        .contains("原始手写推导过程"));

    let peers = find_study_peers(&config.vault_dir, &db, Some("柱坐标"), 14).unwrap();
    assert!(!peers.is_empty());

    // Verify ui:// resource & overview dashboard
    let dash_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "tools/call",
            "params": { "name": "dashboard", "arguments": {} }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(
        dash_res["result"]["structuredContent"]["members"]
            .as_array()
            .unwrap()
            .len()
            >= 2
    );
    assert_eq!(dash_res["result"]["structuredContent"]["schema_version"], 3);
    assert_eq!(
        dash_res["result"]["structuredContent"]["heatmap"]
            .as_array()
            .unwrap()
            .len(),
        252
    );
    assert!(!dash_res["result"]["structuredContent"]["activities"]
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(dash_res["result"]["structuredContent"]["can_revert"], true);
    let graph_nodes = dash_res["result"]["structuredContent"]["graph"]["nodes"]
        .as_array()
        .unwrap();
    assert!(graph_nodes
        .iter()
        .any(|n| n["kind"] == "gap" && n["slug"] == "gauss-law"));
    assert!(graph_nodes
        .iter()
        .all(|n| n["kind"] == "concept" || n["kind"] == "gap"));
    assert!(dash_res["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .starts_with("共学看板"));
    assert!(!dash_res["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("人在学"));

    // Verify explore global entrypoint defaults to mode='global' and supports view='pixel' -> 'explore'
    let explore_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&xavier_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 71,
            "method": "tools/call",
            "params": { "name": "explore", "arguments": { "focus_slug": "cylindrical-curl" } }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(explore_res["result"]["structuredContent"]["mode"], "global");
    assert_eq!(
        explore_res["result"]["structuredContent"]["focus_slug"],
        "cylindrical-curl"
    );

    let pixel_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&xavier_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 710,
            "method": "tools/call",
            "params": { "name": "explore", "arguments": { "view": "pixel" } }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(pixel_res["result"]["structuredContent"]["mode"], "explore");

    // Verify dashboard(view='note', update_focus=false) does NOT bump member_focus.rev
    let focus_before: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&xavier_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 711,
            "method": "tools/call",
            "params": { "name": "app_focus", "arguments": {} }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let rev_before = focus_before["result"]["structuredContent"]["rev"]
        .as_i64()
        .unwrap_or(0);

    let ui_note_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&xavier_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 712,
            "method": "tools/call",
            "params": {
                "name": "dashboard",
                "arguments": { "view": "note", "path": "wiki/cylindrical-curl.md", "update_focus": false }
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(ui_note_res["result"]["structuredContent"]["mode"], "note");

    let focus_after: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&xavier_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 713,
            "method": "tools/call",
            "params": { "name": "app_focus", "arguments": {} }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        focus_after["result"]["structuredContent"]["rev"]
            .as_i64()
            .unwrap_or(0),
        rev_before
    );

    // Non-admin cannot invoke app_revert directly
    let non_admin_revert: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&xavier_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 72,
            "method": "tools/call",
            "params": { "name": "app_revert", "arguments": { "target": "HEAD" } }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(non_admin_revert["result"]["isError"], true);

    // Verify app_open_bounty creates a bounty directly from a gap slug
    let open_b_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&xavier_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 73,
            "method": "tools/call",
            "params": {
                "name": "app_open_bounty",
                "arguments": {
                    "title": "高斯定理微分形式边界条件",
                    "gap_slug": "gauss-law"
                }
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(open_b_res["result"]["isError"].is_null(), "{open_b_res:?}");
    let updated_dash = &open_b_res["result"]["structuredContent"]["dashboard"];
    assert_eq!(updated_dash["can_revert"], false);
    assert_eq!(updated_dash["viewer_id"], "xavier");
    assert_eq!(updated_dash["bounties"][0]["gap_slug"], "gauss-law");
    assert_eq!(updated_dash["latest_receipt"]["text"], "悬赏更新");
    assert_eq!(updated_dash["latest_receipt"]["member_id"], "xavier");
    assert!(open_b_res["result"]["structuredContent"]["bounty_id"]
        .as_str()
        .unwrap()
        .starts_with("Q-"));

    assert_eq!(
        count_distinct_members(&[
            HeatmapEntry {
                member_id: "xavier".into(),
                summary: "note1".into(),
                target_path: None,
            },
            HeatmapEntry {
                member_id: "xavier".into(),
                summary: "Q-001".into(),
                target_path: None,
            },
            HeatmapEntry {
                member_id: "conway".into(),
                summary: "note2".into(),
                target_path: None,
            },
        ]),
        2
    );

    let ui_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "resources/read",
            "params": { "uri": concat!("ui://colib/v",env!("CARGO_PKG_VERSION"),"/panel.html") }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let ui_html = ui_res["result"]["contents"][0]["text"].as_str().unwrap();
    assert!(ui_html.contains("CoLib") && ui_html.contains("ui/initialize"));

    let tricky_id = "测试\"id\n{}";
    let cached = client
        .post(format!("{base}/mcp/"))
        .header("mcp-session-id", "xavier-session")
        .bearer_auth(&xavier_tok)
        .json(
            &json!({"jsonrpc":"2.0","id":tricky_id,"method":"resources/read",
              "params":{"uri":concat!("ui://colib/v",env!("CARGO_PKG_VERSION"),"/panel.html")}}),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(cached.headers()["mcp-session-id"], "xavier-session");
    assert_eq!(cached.headers()["content-type"], "application/json");
    let expected = cached.content_length().unwrap();
    let bytes = cached.bytes().await.unwrap();
    assert_eq!(expected, bytes.len() as u64);
    let reply: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(reply["id"], tricky_id);
    assert_eq!(reply["result"], ui_res["result"]);

    // Old threads can replay a saved resource URI even after tool discovery
    // advertises the new one. The aliases must still pass normal authentication.
    let old_uri = "ui://colib/v0.6.2/panel.html";
    let read_panel = |uri: &str| {
        client.post(format!("{base}/mcp")).json(&json!({
            "jsonrpc":"2.0", "id":tricky_id, "method":"resources/read", "params":{"uri":uri}
        }))
    };
    assert_eq!(read_panel(old_uri).send().await.unwrap().status(), 401);
    let saved: Value = read_panel(old_uri)
        .bearer_auth(&xavier_tok)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(saved["id"], tricky_id);
    let old_content = &saved["result"]["contents"][0];
    assert_eq!(old_content["uri"], old_uri);
    assert_eq!(
        old_content["_meta"],
        ui_res["result"]["contents"][0]["_meta"]
    );
    assert!(old_content["text"].as_str() == Some(ui_html));
    for uri in [
        "ui://other/v0.6.2/panel.html",
        "ui://colib/v0.6.2/../panel.html",
        "ui://colib/v0.6.2/panel.html?query",
        "ui://colib/v0.6.2/other.html",
        "ui://colib/v99.0.0/panel.html",
        "ui://colib/v0.6.02/panel.html",
    ] {
        let bad: Value = read_panel(uri)
            .bearer_auth(&admin_tok)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(bad["error"]["code"], -32602, "{uri}");
    }

    // 7. Upload a long 35-page PDF -> cataloged immediately, verify pdf view & slice
    let long_pdf_path = tmp.path().join("griffiths-demo.pdf");
    create_sample_pdf(&long_pdf_path, 35, "Griffiths Electrodynamics Demo");
    let pdf_bytes = fs::read(&long_pdf_path).unwrap();
    let boundary = "----colibTestBoundary7d91";
    let mut mp_body: Vec<u8> = Vec::new();
    mp_body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"title\"\r\n\r\nGriffiths Electrodynamics Demo\r\n\
             --{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"griffiths-demo.pdf\"\r\nContent-Type: application/pdf\r\n\r\n"
        )
        .as_bytes(),
    );
    mp_body.extend_from_slice(&pdf_bytes);
    mp_body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

    let upload_resp = client
        .post(format!("{base}/api/upload"))
        .bearer_auth(&admin_tok)
        .header(
            "Content-Type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(mp_body)
        .send()
        .await
        .unwrap();
    assert_eq!(upload_resp.status(), 201);
    let upload_json: Value = upload_resp.json().await.unwrap();
    assert_eq!(upload_json["mode"], "pdf_netdisk");
    let book_slug = upload_json["book_slug"].as_str().unwrap().to_string();

    // Verify locate(view="books") lists the uploaded PDF with download_url
    let books_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 80,
            "method": "tools/call",
            "params": { "name": "locate", "arguments": { "view": "books" } }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(
        books_res["result"]["structuredContent"]["books"][0]["download_url"]
            .as_str()
            .unwrap()
            .contains(&format!("/api/books/{book_slug}/pdf"))
    );

    // Verify GET /api/books/{book_slug}/pdf requires auth and serves valid PDF bytes
    let dl_unauth = client
        .get(format!("{base}/api/books/{book_slug}/pdf"))
        .send()
        .await
        .unwrap();
    assert_eq!(dl_unauth.status(), 401);
    let dl_ok = client
        .get(format!("{base}/api/books/{book_slug}/pdf"))
        .bearer_auth(&xavier_tok)
        .send()
        .await
        .unwrap();
    assert_eq!(dl_ok.status(), 200);
    let dl_bytes = dl_ok.bytes().await.unwrap();
    assert!(dl_bytes.starts_with(b"%PDF-"));

    let pdf_view_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 81,
            "method": "tools/call",
            "params": {
                "name": "dashboard",
                "arguments": { "view": "pdf", "book_slug": book_slug, "page": 2 }
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(pdf_view_res["result"]["structuredContent"]["mode"], "pdf");
    assert_eq!(pdf_view_res["result"]["structuredContent"]["page"], 2);

    let page_slice_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 82,
            "method": "tools/call",
            "params": {
                "name": "app_pdf_page",
                "arguments": { "book_slug": book_slug, "page": 2 }
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let page_b64 = page_slice_res["result"]["structuredContent"]["pdf_base64"]
        .as_str()
        .unwrap();
    let page_bytes = base64::engine::general_purpose::STANDARD
        .decode(page_b64)
        .unwrap();
    assert!(page_bytes.starts_with(b"%PDF-"));
    let cache_file = config
        .data_dir
        .join("tmp")
        .join("pdf-cache")
        .join(&book_slug)
        .join("p2.pdf");
    assert!(
        cache_file.is_file(),
        "single-page preview should be cached on disk"
    );

    // Second preview call hits disk cache seamlessly
    let page_slice_cached: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 83,
            "method": "tools/call",
            "params": {
                "name": "app_pdf_page",
                "arguments": { "book_slug": book_slug, "page": 2 }
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        page_slice_cached["result"]["structuredContent"]["byte_len"],
        page_bytes.len()
    );

    // 8. Admin lint (pure logic) & admin revert (raw preserved)
    let lint_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "tools/call",
            "params": { "name": "admin", "arguments": { "action": "lint" } }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let report_path = lint_res["result"]["structuredContent"]["report_path"]
        .as_str()
        .unwrap();
    assert!(config.vault_dir.join(report_path).exists());

    let rev_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/call",
            "params": { "name": "admin", "arguments": { "action": "revert", "target": merge_commit } }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(rev_res["result"]["isError"].is_null(), "{rev_res:?}");
    assert!(
        config.vault_dir.join(&raw_path).exists()
            && config.vault_dir.join(&merge_raw_path).exists(),
        "raw submissions must remain intact after revert"
    );

    // 9. Build sanitized GitHub Pages HTML & export client pack (verifies --ssl-no-revoke)
    let dash = rebuild_derived_files(&config.vault_dir, &db).unwrap();
    let pages_html = render_github_pages_html(&serde_json::to_string(&dash).unwrap());
    assert!(pages_html.contains("colib-data") && pages_html.contains(&dash.today));

    let pack_dir = tmp.path().join("client_pack");
    export_client_pack(&pack_dir, &base, "xavier", &xavier_tok).unwrap();
    let skill_dir = pack_dir.join("skills").join("colib-librarian");
    let ps1 = fs::read_to_string(skill_dir.join("scripts").join("upload.ps1")).unwrap();
    assert!(ps1.contains("--ssl-no-revoke"));
    let dl_ps1 = fs::read_to_string(skill_dir.join("scripts").join("download.ps1")).unwrap();
    assert!(dl_ps1.contains("--ssl-no-revoke"));
    assert!(
        dl_ps1.contains("EscapeDataString($BookSlug)") && dl_ps1.contains("/api/books/$id/pdf")
    );
    let dl_sh = fs::read_to_string(skill_dir.join("scripts").join("download.sh")).unwrap();
    assert!(dl_sh.contains("/api/books/$(encode_id") && dl_sh.contains("BOOK_SLUG"));
    let skill_md_text = fs::read_to_string(skill_dir.join("SKILL.md")).unwrap();
    assert!(!skill_md_text.contains(&xavier_tok));
    assert!(skill_md_text.contains("locate"));
    assert!(skill_md_text.contains("commit"));
}

#[test]
fn test_migrate_flat_wiki() {
    let tmp = TempDir::new().unwrap();
    let vault_dir = tmp.path().join("vault");
    init_vault(&vault_dir).unwrap();

    fs::create_dir_all(vault_dir.join("raw").join("conway").join("2026")).unwrap();
    fs::create_dir_all(vault_dir.join("wiki").join("concepts")).unwrap();
    fs::create_dir_all(vault_dir.join("wiki").join("sources")).unwrap();

    fs::write(
        vault_dir
            .join("raw")
            .join("conway")
            .join("2026")
            .join("2026-12-14-electric-potential.md"),
        "# Electric Potential\n\nLine integral of E is path independent.\n",
    )
    .unwrap();
    fs::write(
        vault_dir.join("wiki").join("sources").join("2026-12-14-electric-potential.md"),
        "# 导读：Electric Potential\n\n- 原始资料：`raw/conway/2026/2026-12-14-electric-potential.md`\n",
    )
    .unwrap();
    fs::write(
        vault_dir.join("wiki").join("concepts").join("electric-potential.md"),
        "---\ntitle: Electric Potential\ntype: concept\ntags:\n- note\n- electrostatics\ncontributors:\n- conway\nupdated: 2026-12-15\n---\n\n# Electric Potential\n\n## 馆藏权威出处\n- [《Griffiths 4e》§2.3 Electrostatics]\n\n## 小组共学理解\n- [@conway, 2026-12-15 · [[wiki/sources/2026-12-14-electric-potential.md]]]\n\n## 关联概念\n- [[INDEX.md]]\n- [[gauss-law]]\n",
    )
    .unwrap();

    let report = migrate_flat_wiki(&vault_dir).unwrap();
    assert_eq!(
        report.migrated_pages,
        vec!["wiki/electric-potential.md".to_string()]
    );
    assert_eq!(report.removed_legacy_files, 1);
    assert_eq!(report.removed_source_wrappers, 1);
    assert!(!vault_dir.join("wiki").join("concepts").exists());
    assert!(!vault_dir.join("wiki").join("sources").exists());

    let migrated =
        fs::read_to_string(vault_dir.join("wiki").join("electric-potential.md")).unwrap();
    assert!(migrated.contains("raw/conway/2026/2026-12-14-electric-potential.md"));
    assert!(migrated.contains("gauss-law"));
    assert!(!migrated.contains("title:"));
    assert!(!migrated.contains("contributors:"));

    let db = Db::open_in_memory().unwrap();
    assert_eq!(sync_wiki_index(&vault_dir, &db).unwrap(), 1);
    let node = db.get_wiki_node("electric-potential").unwrap().unwrap();
    assert_eq!(node.contributors, vec!["conway".to_string()]);
    assert_eq!(node.links, vec!["gauss-law".to_string()]);
}

#[test]
fn test_prompt_store_embedded_and_hot_override() {
    let embedded = PromptStore::embedded();
    let default_inst = embedded.mcp_instructions();
    assert!(default_inst.contains("locate"));
    assert!(default_inst.contains("commit"));
    assert!(default_inst.contains("不要求双层引证"));
    assert!(default_inst.contains("show_colib"));
    assert!(default_inst.contains("citations=[]"));
    assert!(embedded
        .skill_bounty_review()
        .contains("\"action\": \"submit\""));
    assert!(embedded.skill_bounty_review().contains("submission_id"));
    assert!(embedded
        .skill_handwriting()
        .contains("transcription_confirmed"));
    assert!(embedded
        .skill_upload_transform()
        .contains("raw.revision_of"));
    assert!(embedded
        .skill_bounty_review()
        .contains("发榜人在详情里亲自"));
    assert!(!embedded
        .skill_bounty_review()
        .contains("\"action\": \"solve\""));
    assert!(embedded
        .skill_query_and_cite()
        .contains("pin_to_panel=false"));
    assert!(embedded.skill_upload_transform().contains("request_id"));
    assert!(default_inst.contains("中文"));
    assert!(embedded.skill_constitution().contains("中文"));
    assert!(embedded.agent_guide().contains("原稿"));
    assert!(embedded
        .render_skill_md("test")
        .contains("references/agent-guide.md"));
    assert!(embedded
        .skill_init_workflow()
        .contains("pin_to_panel=false"));
    assert!(embedded.skill_init_workflow().contains("topology"));
    assert!(embedded.skill_upload_transform().contains("严禁"));

    let tmp = TempDir::new().unwrap();
    fs::write(
        tmp.path().join("mcp_instructions.md"),
        "Custom runtime prompt override",
    )
    .unwrap();
    fs::create_dir_all(tmp.path().join("skill/references")).unwrap();
    fs::write(
        tmp.path().join("skill/references/agent-guide.md"),
        "local guide",
    )
    .unwrap();
    let overridden = PromptStore::new(Some(tmp.path().to_path_buf()));
    assert_eq!(overridden.agent_guide(), "local guide");
    assert_eq!(
        overridden.mcp_instructions(),
        "Custom runtime prompt override"
    );
    assert!(overridden.skill_init_workflow().contains("init"));
}

#[tokio::test]
async fn test_core_service_and_mcp_stdio_roundtrip() {
    let tmp = TempDir::new().unwrap();
    let cfg = AppConfig::for_test(tmp.path().join("data"));
    init_vault(&cfg.vault_dir).unwrap();
    let db = Db::open(&cfg.db_path).unwrap();
    let (member, _) = create_member(&db, "conway", "Conway", true, None).unwrap();
    let config = Arc::new(cfg);
    let prompts = Arc::new(PromptStore::new(Some(config.prompts_dir.clone())));
    let service = CoreService::new(config, db, prompts);

    let loc = service.locate_wiki(None, 8).unwrap();
    assert_eq!(loc.mode, "directory");

    let schema = service.config.vault_dir.join("SCHEMA.md");
    let initial = fs::read_to_string(&schema).unwrap();
    assert!(
        initial.contains("action:\"submit\"")
            && initial.contains("只有发榜人")
            && initial.contains("保持开放")
    );
    assert!(!initial.contains("双层引证"));
    let old = "# 旧版团队规范\n\n双层引证。自定义补充。\n";
    fs::write(&schema, old).unwrap();
    init_vault(&service.config.vault_dir).unwrap();
    let reply=process_stdio_line(&service, &member, r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"read","arguments":{"path":"SCHEMA.md"}}}"#).await.unwrap();
    let result = &reply["result"]["structuredContent"];
    assert!(result["compatibility_note"]
        .as_str()
        .unwrap()
        .contains("不为补引证查 PDF"));
    assert_eq!(result["items"][0]["markdown"], old.trim());
    assert_eq!(fs::read_to_string(&schema).unwrap(), old);

    let notif = process_stdio_line(
        &service,
        &member,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
    )
    .await;
    assert!(notif.is_none());

    let init_reply = process_stdio_line(
        &service,
        &member,
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#,
    )
    .await
    .unwrap();
    assert_eq!(init_reply["result"]["protocolVersion"], "2025-06-18");
    assert!(init_reply["result"]["instructions"]
        .as_str()
        .unwrap()
        .contains("dashboard"));

    let guide = process_stdio_line(
        &service, &member, r#"{"jsonrpc":"2.0","id":"guide","method":"tools/call","params":{"name":"locate","arguments":{"view":"guide"}}}"#
    ).await.unwrap();
    assert_eq!(
        guide["result"]["content"][0]["text"],
        include_str!("../AGENT_GUIDE.md")
    );
    assert_eq!(
        guide["result"]["structuredContent"]["version"],
        env!("CARGO_PKG_VERSION")
    );
    let handwriting = process_stdio_line(
        &service, &member, r#"{"jsonrpc":"2.0","id":"handwriting","method":"tools/call","params":{"name":"locate","arguments":{"view":"guide","section":"handwriting"}}}"#
    ).await.unwrap();
    assert_eq!(
        handwriting["result"]["content"][0]["text"],
        include_str!("../src/prompts/skill/handwriting.md")
    );
    assert!(service.get_member_focus(&member.id).unwrap().is_none());

    let list_reply = process_stdio_line(
        &service,
        &member,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
    )
    .await
    .unwrap();
    let tools = list_reply["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 20);

    let dash_reply = process_stdio_line(
        &service,
        &member,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"dashboard","arguments":{"view":"overview"}}}"#,
    )
    .await
    .unwrap();
    assert_eq!(
        dash_reply["result"]["structuredContent"]["mode"],
        "overview"
    );
    assert!(dash_reply["result"]["structuredContent"]
        .get("streak")
        .is_none());
    assert!(!dash_reply["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("连学"));

    // Batch order and IDs survive mixed notifications, a large embedded
    // resource, an invalid request and a well-formed unknown resource.
    let batch = json!([
        {"jsonrpc":"2.0", "method":"notifications/initialized"},
        {"jsonrpc":"2.0", "id":"map", "method":"resources/read",
         "params":{"uri":"ui://colib/v0.6.2/panel.html"}},
        {"jsonrpc":"2.0", "id":91, "method":false},
        {"jsonrpc":"2.0", "id":"missing", "method":"resources/read",
         "params":{"uri":"ui://colib/absent.html"}},
        {"jsonrpc":"2.0", "id":92, "method":"ping"}
    ]);
    let batch = process_stdio_line(&service, &member, &batch.to_string())
        .await
        .unwrap();
    assert_eq!(batch.as_array().unwrap().len(), 4);
    assert_eq!(batch[0]["id"], "map");
    assert_eq!(
        batch[0]["result"]["contents"][0]["uri"],
        "ui://colib/v0.6.2/panel.html"
    );
    assert!(batch[0].get("error").is_none());
    assert_eq!(
        batch[0]["result"]["contents"][0]["text"].as_str().unwrap(),
        colib::adapters::ui::render_mcp_panel_html()
    );
    assert_eq!(batch[1]["id"], 91);
    assert_eq!(batch[1]["error"]["code"], -32600);
    assert_eq!(batch[2]["id"], "missing");
    assert_eq!(batch[2]["error"]["code"], -32602);
    assert!(batch[2].get("result").is_none());
    assert_eq!(batch[3], json!({"jsonrpc":"2.0","id":92,"result":{}}));

    let bad_reply = process_stdio_line(&service, &member, "{not json")
        .await
        .unwrap();
    assert_eq!(bad_reply["error"]["code"], -32700);
}

#[tokio::test]
async fn test_skill_example_and_commit_preflight() {
    let tmp = TempDir::new().unwrap();
    let cfg = AppConfig::for_test(tmp.path().join("data"));
    init_vault(&cfg.vault_dir).unwrap();
    git::ensure_repo(&cfg.vault_dir, &cfg.git_branch, None).unwrap();
    let db = Db::open_in_memory().unwrap();
    let (member, _) = create_member(&db, "xavier", "Xavier", false, None).unwrap();
    let prompts = Arc::new(PromptStore::embedded());
    let manual = prompts.skill_upload_transform();
    let example = manual
        .split("```json")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    // The guide shows only the Wiki fields the model supplies. The local
    // workbench adds the member-selected source before calling notes.
    let updates: Value = serde_json::from_str(example).unwrap();
    assert_eq!(updates.as_array().unwrap().len(), 1);
    let request = json!({
        "raw": {"title":"电势零点","content":"把电势整体抬高，边界上的差值会变吗？"},
        "wiki_updates":updates
    });
    let proposal = json!({"action":"prepare","operation":"publish","request":request});
    let service = CoreService::new(Arc::new(cfg), db, prompts);
    // Test the assembled request via MCP, then the shared inner contract
    // against each validation error. A preview must not create a vault file.
    let rpc = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{
        "name":"notes","arguments":proposal}});
    let preview = process_stdio_line(&service, &member, &rpc.to_string())
        .await
        .unwrap();
    let pending = &preview["result"]["structuredContent"];
    assert_eq!(pending["status"], "pending", "{pending}");
    assert_eq!(pending["impact"]["pages"][0]["slug"], "potential-reference");
    assert!(pending.get("guard").is_none());
    let vault = &service.config.vault_dir;
    let wiki = vault.join("wiki/potential-reference.md");

    // Failed preflight cannot leave a raw archive or a partial Wiki behind.
    for case in [
        "missing-raw",
        "duplicate",
        "closed-bounty",
        "stale",
        "not-h1",
        "repeated-tags",
        "missing-sources",
        "source-parent",
    ] {
        let mut bad = request.clone();
        match case {
            "missing-raw" => bad["raw"] = Value::Null,
            "stale" => bad["wiki_updates"][0]["base_sha"] = json!("page-has-been-deleted"),
            "not-h1" => bad["wiki_updates"][0]["markdown_body"] = json!("intro\n# Title"),
            "repeated-tags" => {
                bad["wiki_updates"][0]["tags"] = json!(["电势", "electric", "V", " ELECTRIC "])
            }
            "missing-sources" => {
                bad["raw"] = Value::Null;
                bad["wiki_updates"][0]["markdown_body"] = json!("# 标题\n\n没有来源");
                bad["wiki_updates"][0]["sources"] = json!([]);
            }
            "source-parent" => bad["wiki_updates"][0]["sources"] = json!(["library/../SHELF.md"]),
            "duplicate" => bad["wiki_updates"]
                .as_array_mut()
                .unwrap()
                .push(request["wiki_updates"][0].clone()),
            _ => bad["bounty"] = json!({"action": "solve", "bounty_id": "Q-999"}),
        }
        let result = service
            .commit_knowledge(&member, serde_json::from_value(bad).unwrap())
            .await;
        assert!(result.is_err(), "{case}");
        assert!(!wiki.exists() && !vault.join("raw/xavier").exists());
    }
    assert!(!service.db.has_wiki_nodes().unwrap());
    let first = service
        .commit_knowledge(&member, serde_json::from_value(request.clone()).unwrap())
        .await
        .unwrap();
    let live = service.dashboard_overview().unwrap();
    let receipt = live.latest_receipt.unwrap();
    assert_eq!(Some(receipt.commit_hash), first.commit_hash);
    let raw1 = first.raw_path.unwrap();
    let body1 = fs::read_to_string(&wiki).unwrap();
    assert!(body1.contains(&format!(" · {raw1}]")));
    assert!(!body1.contains("{{colib:raw-citation}}"));
    assert!(service.db.has_wiki_nodes().unwrap());

    // The next upload has the same title but must cite its own actual filename.
    let mut second = request;
    second["wiki_updates"][0]["slug"] = json!("another-concept");
    second["raw"]["content"] = json!("Keep {{colib:raw-citation}} literal in raw.");
    let next = service
        .commit_knowledge(&member, serde_json::from_value(second).unwrap())
        .await
        .unwrap();
    // The dashboard stored in this commit cannot yet know its own hash.
    let snapshot_path = vault.join("dashboard-data.json");
    let snapshot = fs::read_to_string(&snapshot_path).unwrap();
    let mut live = service.dashboard_overview().unwrap();
    assert_eq!(
        live.latest_receipt.as_ref().unwrap().commit_hash,
        next.commit_hash.unwrap()
    );
    assert_eq!(snapshot, fs::read_to_string(&snapshot_path).unwrap());
    assert!(!snapshot.contains("can_revert"));
    let today = live.today.clone();
    let n = live.activities.len();
    live.today = "2000-01-01".into();
    live.heatmap.pop();
    colib::core::vault::refresh_dashboard_activity(&mut live, &service.db).unwrap();
    assert_eq!(live.today, today);
    assert_eq!(live.heatmap.len(), 252);
    assert_eq!(live.heatmap.last().unwrap().date, today);
    let count = live.activities.len();
    assert!(count >= n);
    colib::core::vault::refresh_dashboard_activity(&mut live, &service.db).unwrap();
    assert_eq!(live.activities.len(), count);
    let raw2 = next.raw_path.unwrap();
    assert_ne!(raw1, raw2);
    let body2 = fs::read_to_string(vault.join("wiki/another-concept.md")).unwrap();
    assert!(body2.contains(&format!(" · {raw2}]")));
    assert!(fs::read_to_string(vault.join(raw2))
        .unwrap()
        .contains("{{colib:raw-citation}}"));
    assert_eq!(body1, fs::read_to_string(wiki).unwrap());
}

#[test]
fn test_export_antigravity_plugin_bundle() {
    let tmp = TempDir::new().unwrap();
    let prompts = PromptStore::embedded();

    let remote_out = tmp.path().join("remote");
    export_client_pack_with_options(
        &remote_out,
        "https://colib.example.com",
        "xavier",
        "clb_xavier_secret",
        &prompts,
        None,
    )
    .unwrap();
    let plugin_dir = remote_out.join("plugins").join("colib");
    let manifest: Value =
        serde_json::from_str(&fs::read_to_string(plugin_dir.join("plugin.json")).unwrap()).unwrap();
    assert_eq!(manifest["name"], "colib");
    // A server-only dashboard update keeps the signed client release.
    assert_eq!(manifest["version"], colib::CLIENT_VERSION);
    assert_eq!(manifest["logo"], "assets/logo.svg");
    assert!(plugin_dir.join("assets").join("logo.svg").is_file());
    assert!(plugin_dir.join("rules").join("AGENTS.md").is_file());
    assert!(remote_out.join("AGENTS.md").is_file());
    assert!(plugin_dir
        .join("skills")
        .join("colib-librarian")
        .join("references")
        .join("constitution.md")
        .is_file());
    let ps1 = fs::read_to_string(
        plugin_dir
            .join("skills")
            .join("colib-librarian")
            .join("scripts")
            .join("upload.ps1"),
    )
    .unwrap();
    assert!(ps1.contains("--ssl-no-revoke"));

    let local_out = tmp.path().join("local");
    let spec = LocalStdioSpec {
        binary_path: PathBuf::from(r"C:\example\colib\target\release\colib.exe"),
        data_dir: PathBuf::from(r"C:\example\colib\data"),
        http_port: Some(3456),
    };
    export_client_pack_with_options(
        &local_out,
        "http://127.0.0.1:3456",
        "conway",
        "clb_conway_secret",
        &prompts,
        Some(&spec),
    )
    .unwrap();
    let local_plugin = local_out.join("plugins").join("colib");
    let local_mcp: Value =
        serde_json::from_str(&fs::read_to_string(local_plugin.join("mcp_config.json")).unwrap())
            .unwrap();
    assert_eq!(
        local_mcp["mcpServers"]["colib"]["command"],
        r"C:\example\colib\target\release\colib.exe"
    );
}

#[test]
fn test_open_questions_optional_image_parsing() {
    let tmp = TempDir::new().unwrap();
    init_vault(tmp.path()).unwrap();
    fs::write(
        tmp.path().join("wiki").join("OPEN_QUESTIONS.md"),
        "# 悬赏墙\n\n## 待解\n\n- [ ] **Q-001** | @xavier | 2026-12-15 | 《Griffiths 4e》§2.3 | 无限长直导线电势参考点\n- [ ] **Q-002** | @yukawa | 2026-12-15 | 《Griffiths 4e》§3.2 | 接地平面镜像法唯一性 | img:data:image/png;base64,AAAA\n\n## 已解决\n",
    )
    .unwrap();
    let parsed = colib::core::vault::parse_open_questions(tmp.path()).unwrap();
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].image, None);
    assert_eq!(
        parsed[1].image.as_deref(),
        Some("data:image/png;base64,AAAA")
    );
    assert_eq!(parsed[1].title, "接地平面镜像法唯一性");
}

#[test]
fn test_git_commit_and_push_with_bare_remote_rebase() {
    let tmp = TempDir::new().unwrap();
    let bare = tmp.path().join("remote.git");
    let clone_a = tmp.path().join("clone_a");
    let clone_b = tmp.path().join("clone_b");

    std::process::Command::new("git")
        .args(["init", "--bare", "-b", "main"])
        .arg(&bare)
        .output()
        .unwrap();

    let remote_url = bare.to_string_lossy().into_owned();

    init_vault(&clone_a).unwrap();
    let h0 = git::commit_and_push(&clone_a, "main", Some(&remote_url), true, "init vault")
        .unwrap()
        .unwrap();
    assert!(!h0.is_empty());
    assert!(git::commit_all(&clone_a, "no changes").unwrap().is_none());

    let clone_out = std::process::Command::new("git")
        .args(["clone", "-b", "main"])
        .arg(&bare)
        .arg(&clone_b)
        .output()
        .unwrap();
    assert!(clone_out.status.success(), "{:?}", clone_out);
    for args in [
        &["config", "user.name", "Xavier"][..],
        &["config", "user.email", "xavier@colib.local"][..],
    ] {
        std::process::Command::new("git")
            .args(args)
            .current_dir(&clone_b)
            .output()
            .unwrap();
    }
    fs::write(clone_b.join("concurrent.md"), "from peer").unwrap();
    let _ = git::commit_and_push(&clone_b, "main", Some(&remote_url), true, "peer commit").unwrap();

    fs::write(clone_a.join("local.md"), "from peer2").unwrap();
    let post_rebase_hash =
        git::commit_and_push(&clone_a, "main", Some(&remote_url), true, "local commit")
            .unwrap()
            .unwrap();
    assert!(!post_rebase_hash.is_empty());
    let head = std::process::Command::new("git")
        .args(["rev-parse", "--short", "main"])
        .current_dir(&bare)
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&head.stdout).trim(),
        post_rebase_hash
    );
    assert!(
        git::commit_and_push(&clone_a, "main", Some(&remote_url), true, "no change")
            .unwrap()
            .is_none()
    );
    assert!(git::revert_commit(&clone_a, "--help").is_err());
    assert!(clone_a.join("concurrent.md").is_file());
    assert!(clone_a.join("local.md").is_file());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_bounty_shared_claims_rewards_and_agent_review() {
    use colib::core::db::MemberRecord;
    async fn action(s: &CoreService, m: &MemberRecord, verb: &str, slug: Option<&str>) -> Value {
        let req = json!({"jsonrpc":"2.0","id":"bounty","method":"tools/call",
            "params":{"name":"app_bounty","arguments":{"bounty_id":"Q-002","action":verb,"solution_slug":slug}}});
        let response = process_stdio_line(s, m, &req.to_string()).await.unwrap();
        assert!(response.get("result").is_some(), "{response:?}");
        response["result"].clone()
    }

    let tmp = TempDir::new().unwrap();
    let cfg = AppConfig::for_test(tmp.path().join("data"));
    let vault = &cfg.vault_dir;
    init_vault(vault).unwrap();
    git::ensure_repo(vault, &cfg.git_branch, None).unwrap();
    let file = vault.join("wiki/OPEN_QUESTIONS.md");
    let old_row =
        "- [x] **Q-001** | @xavier | 2026-12-15 | solved:@conway | §1 | 旧题 | img:before.png";
    fs::write(
        &file,
        format!("# 问题\n\n保留这行说明\n\n## 待解\n\n## 已解决\n\n{old_row}\n"),
    )
    .unwrap();
    fs::write(vault.join("wiki/potential.md"), "# 电势\n\n$V=0$\n").unwrap();
    let db = Db::open_in_memory().unwrap();
    let (first, _) = create_member(&db, "xavier", "Xavier", false, None).unwrap();
    let (other, _) = create_member(&db, "conway", "Conway", true, None).unwrap();
    let (third, _) = create_member(&db, "yukawa", "Yukawa", false, None).unwrap();
    let service = CoreService::new(Arc::new(cfg.clone()), db, Arc::new(PromptStore::embedded()));
    let unknown_reward = json!({"bounty":{"action":"open","title":"示例","reward":"other"}});
    assert!(service
        .commit_knowledge(&first, serde_json::from_value(unknown_reward).unwrap())
        .await
        .is_err());
    let open = json!({"bounty":{
        "action":"open","title":"求 |E| 的值 | img:并非图片","citation":"示例 | §2\n出处","gap_slug":"field","reward":"coffee"
    }});
    let result = service
        .commit_knowledge(&first, serde_json::from_value(open).unwrap())
        .await
        .unwrap();
    assert_eq!(result.bounty_id.as_deref(), Some("Q-002"));
    let graph_before = fs::read(vault.join("graph.json")).unwrap();
    let before = service.bounty_status("Q-002").await.unwrap();
    assert_eq!(before.citation, "示例 | §2 出处");
    assert_eq!(before.title, "求 |E| 的值 | img:并非图片");
    assert!(before.image.is_none());
    assert_eq!(
        action(&service, &first, "solve", Some("potential")).await["isError"],
        true
    );

    let barrier = Arc::new(tokio::sync::Barrier::new(2));
    let race = |member: MemberRecord| {
        let service = service.clone();
        let barrier = barrier.clone();
        tokio::spawn(async move {
            barrier.wait().await;
            action(&service, &member, "claim", None).await
        })
    };
    let (a, b) = tokio::join!(race(first.clone()), race(other.clone()));
    let (a, b) = (a.unwrap(), b.unwrap());
    for response in [&a, &b] {
        let data = &response["structuredContent"];
        assert!(data.get("dashboard").is_none());
        assert!(data["latest_receipt"]["commit_hash"].is_string());
        assert_eq!(data["bounty"]["id"], "Q-002");
    }
    assert!(
        a["isError"].is_null() && b["isError"].is_null(),
        "{a:?} {b:?}"
    );
    let current = action(&service, &other, "status", None).await;
    let item = &current["structuredContent"]["bounty"];
    assert_eq!(item["status"], "claimed");
    assert_eq!(item["gap_slug"], "field");
    assert_eq!(item["reward"], "coffee");
    let names = item["claimants"].as_array().unwrap();
    assert_eq!(names.len(), 2);
    assert!(names.contains(&json!("xavier")) && names.contains(&json!("conway")));
    assert!(current["structuredContent"].get("dashboard").is_none());
    let claimed = fs::read(&file).unwrap();
    for (who, verb) in [(&other, "claim"), (&third, "release"), (&first, "solve")] {
        assert_eq!(
            action(&service, who, verb, Some("potential")).await["isError"],
            true
        );
    }
    let review = |slug: &str, resolution: &str| {
        serde_json::from_value(json!({
        "bounty":{"action":"review", "verdict":"pass","bounty_id":"Q-002", "resolution":resolution, "solution_slug":slug,"solution_sha":colib::core::vault::content_sha256("# 电势\n\n$V=0$\n")}
    })).unwrap()
    };
    assert!(service
        .commit_knowledge(&third, review("potential", "无关的成员"))
        .await
        .is_err());
    assert!(service
        .commit_knowledge(&other, review("missing", "不存在的解答"))
        .await
        .is_err());
    assert!(service
        .commit_knowledge(&other, review("potential", "   "))
        .await
        .is_err());
    assert_eq!(claimed, fs::read(&file).unwrap());
    assert!(action(&service, &first, "release", None).await["isError"].is_null());
    assert_eq!(
        service.bounty_status("Q-002").await.unwrap().claimants,
        vec!["conway"]
    );
    assert!(action(&service, &other, "release", None).await["isError"].is_null());
    assert_eq!(service.bounty_status("Q-002").await.unwrap(), before);
    for actor in [&other, &first] {
        assert!(action(&service, actor, "claim", None).await["isError"].is_null());
    }
    let verdict = "若该区域内 V 恒为零，则 |E| = 0，见 [[potential]]";
    let mut req = json!({"jsonrpc":"2.0","id":"agent","method":"tools/call",
        "params":{"name":"commit","arguments":{"bounty":{"action":"solve","bounty_id":"Q-002","solution_slug":"potential","resolution":verdict}}}});
    let rejected = process_stdio_line(&service, &other, &req.to_string())
        .await
        .unwrap();
    assert_eq!(rejected["result"]["isError"], true);
    assert_eq!(
        rejected["result"]["structuredContent"]["error_code"],
        "manual_archive_required"
    );
    let mut change = review("potential", verdict);
    change.bounty.as_mut().unwrap().verdict = Some("revise".into());
    service.commit_knowledge(&other, change).await.unwrap();
    let revise = service.bounty_status("Q-002").await.unwrap();
    assert_eq!(revise.status, "claimed");
    assert!(service
        .archive_bounty(&other, "Q-002", &revise.assessment.unwrap().id)
        .await
        .is_err());
    req["params"]["arguments"] = serde_json::to_value(review("potential", verdict)).unwrap();
    let receipt = process_stdio_line(&service, &other, &req.to_string())
        .await
        .unwrap();
    assert_eq!(
        receipt["result"]["structuredContent"]["bounty_id"], "Q-002",
        "{receipt:?}"
    );
    let reviewed = service.bounty_status("Q-002").await.unwrap();
    assert_eq!(reviewed.status, "reviewed");
    assert!(reviewed.solved_at.is_none());
    let review_id = reviewed.assessment.unwrap().id;
    assert!(service
        .archive_bounty(&third, "Q-002", &review_id)
        .await
        .is_err());
    assert!(service
        .archive_bounty(&first, "Q-002", "superseded")
        .await
        .is_err());
    fs::write(vault.join("wiki/potential.md"), "# 电势\n\n$V=1$\n").unwrap();
    assert!(service
        .archive_bounty(&other, "Q-002", &review_id)
        .await
        .is_err());
    assert!(
        service
            .bounty_status("Q-002")
            .await
            .unwrap()
            .assessment
            .unwrap()
            .stale
    );
    fs::write(vault.join("wiki/potential.md"), "# 电势\n\n$V=0$\n").unwrap();
    service
        .commit_knowledge(&other, review("potential", verdict))
        .await
        .unwrap();
    assert!(service
        .archive_bounty(&other, "Q-002", &review_id)
        .await
        .is_err());
    let review_id = service
        .bounty_status("Q-002")
        .await
        .unwrap()
        .assessment
        .unwrap()
        .id;
    let archive = json!({"jsonrpc":"2.0","id":42,"method":"tools/call",
        "params":{"name":"app_bounty","arguments":{"action":"archive","bounty_id":"Q-002","review_id":review_id}}});
    // A positive assessment, including a pre-upgrade review_id, cannot replace
    // a real submission and the author's explicit decision.
    for actor in [&other, &first] {
        let denied = process_stdio_line(&service, actor, &archive.to_string())
            .await
            .unwrap();
        assert_eq!(denied["result"]["isError"], true);
    }
    let submit = serde_json::from_value(json!({"bounty":{
        "action":"submit","bounty_id":"Q-002","solution_slug":"potential",
        "solution_sha":colib::core::vault::content_sha256("# 电势\n\n$V=0$\n")
    }}))
    .unwrap();
    let submitted = service
        .commit_knowledge(&other, submit)
        .await
        .unwrap()
        .changed_bounty
        .unwrap();
    let decision = json!({"jsonrpc":"2.0","id":43,"method":"tools/call",
        "params":{"name":"app_bounty","arguments":{"action":"accept","bounty_id":"Q-002","submission_id":submitted.thread("conway").unwrap().submission_id, "message":verdict}}});
    let accepted = process_stdio_line(&service, &first, &decision.to_string())
        .await
        .unwrap();
    assert_eq!(
        accepted["result"]["structuredContent"]["bounty"]["status"], "claimed",
        "{accepted:?}"
    );
    let mut archive = archive;
    archive["params"]["arguments"]["answers_sha"] =
        accepted["result"]["structuredContent"]["bounty"]["answers"]["sha"].clone();
    let answer = process_stdio_line(&service, &first, &archive.to_string())
        .await
        .unwrap();
    assert_eq!(
        answer["result"]["structuredContent"]["bounty"]["status"], "solved",
        "{answer:?}"
    );
    assert!(service
        .archive_bounty(&other, "Q-002", &review_id)
        .await
        .is_err());
    let alerts = service.db.inbox(&first.id, None, true).unwrap();
    let items = alerts.items.unwrap();
    assert_eq!(items.iter().filter(|i| i.kind == "submit").count(), 1);
    assert_eq!(items.iter().filter(|i| i.kind == "archive").count(), 0);
    assert_eq!(
        service
            .db
            .inbox(&other.id, None, true)
            .unwrap()
            .items
            .unwrap()
            .iter()
            .filter(|i| i.kind == "accept")
            .count(),
        1
    );
    assert_eq!(service.db.inbox(&third.id, None, false).unwrap().unread, 0);
    service.db.mark_seen(&third.id, items[0].id, true).unwrap();
    assert_eq!(
        service.db.inbox(&first.id, None, false).unwrap().unread,
        alerts.unread
    );
    service.db.mark_seen(&first.id, items[0].id, true).unwrap();
    assert_eq!(service.db.inbox(&first.id, None, false).unwrap().unread, 0);
    let solved = service.bounty_status("Q-002").await.unwrap();
    assert_eq!(solved.status, "solved");
    assert_eq!(solved.solved_by.as_deref(), Some("conway"));
    assert_eq!(solved.resolution.as_deref(), Some(verdict));
    assert_eq!(solved.reward.as_deref(), Some("coffee"));
    assert_eq!(solved.claimants, vec!["conway", "xavier"]);
    assert!(solved.solved_at.is_some());
    assert_eq!(solved.solution_slug.as_deref(), Some("potential"));
    let matched = colib::core::search::ListQuery {
        queries: vec!["@xavier 咖啡".to_string()],
        ..Default::default()
    }
    .bounties(service.list_bounties().unwrap());
    assert_eq!(matched.total, 1);
    assert_eq!(matched.items[0].id, "Q-002");
    assert!(service
        .dashboard_overview()
        .unwrap()
        .bounties
        .contains(&solved));
    assert_eq!(
        action(&service, &third, "claim", None).await["isError"],
        true
    );
    assert!(service
        .commit_knowledge(&first, review("potential", verdict))
        .await
        .is_err());
    let text = fs::read_to_string(file).unwrap();
    assert!(text.contains("保留这行说明") && text.contains(old_row));
    assert!(text.contains("solution:[[potential]]"));
    assert_eq!(text.matches("**Q-002**").count(), 1);
    assert_eq!(fs::read(vault.join("graph.json")).unwrap(), graph_before);
    let snapshot = fs::read_to_string(vault.join("dashboard-data.json")).unwrap();
    assert!(
        !snapshot.contains(r#""viewer_id":"#) && !snapshot.contains(r#""can_manage_bounties":"#)
    );
}

#[test]
fn test_universal_kit_is_separate_from_member_credentials_and_honors_prompt_overrides() {
    use colib::adapters::client_kit::export_kit;
    use std::io::Read;
    let dir = TempDir::new().unwrap();
    let out = dir.path().join("CoLib.zip");
    let root = dir.path().join("prompts");
    let overrides = PromptStore::new(Some(root.clone()));
    fs::create_dir_all(root.join("skill")).unwrap();
    fs::write(
        root.join("skill/bounty-review.md"),
        "核实题号、结论和真实依据",
    )
    .unwrap();
    let secret = format!("clb_xavier_{}", "a".repeat(40));
    fs::write(dir.path().join("credentials.json"), &secret).unwrap();
    export_kit(&out, "https://colib.example.com/", &overrides).unwrap();
    let mut archive = zip::ZipArchive::new(fs::File::open(&out).unwrap()).unwrap();
    let names: Vec<_> = archive.file_names().map(str::to_owned).collect();
    assert_eq!(names.len(), 6);
    assert!(!names.iter().any(|name| name.contains("credential")));
    let mut contents = String::new();
    archive
        .by_name("client.json")
        .unwrap()
        .read_to_string(&mut contents)
        .unwrap();
    let data: Value = serde_json::from_str(&contents).unwrap();
    assert_eq!(data["url"], "https://colib.example.com");
    assert_eq!(data["codex"]["name"], "colib");
    let ui = &data["codex"]["extensions"]["com.openai"]["interface"];
    for (field, color) in [("logo", "#18181B"), ("logoDark", "#FFFFFF")] {
        let path = ui[field]
            .as_str()
            .unwrap()
            .strip_prefix("./skills/colib-librarian/")
            .unwrap();
        let svg = data["skill"][path].as_str().unwrap();
        assert!(svg.contains(color));
        assert!(!svg.contains("@media"));
    }
    assert_ne!(ui["logo"], ui["composerIcon"]);
    assert_ne!(ui["logoDark"], ui["composerIconDark"]);
    assert!(data["skill"]["assets/tool-dark.svg"]
        .as_str()
        .unwrap()
        .contains("lucide-book-open"));
    assert!(data["skill"]["scripts/workbench.py"]
        .as_str()
        .unwrap()
        .contains(colib::CLIENT_VERSION));
    assert!(data["logo"]
        .as_str()
        .unwrap()
        .contains("prefers-color-scheme: dark"));
    assert_eq!(
        data["catalog"]["plugins"][0]["source"]["path"],
        "./plugins/colib"
    );
    assert_eq!(
        data["skill"]["references/bounty-review.md"],
        "核实题号、结论和真实依据"
    );
    assert!(data["skill"]["scripts/inspect-notes.py"].is_string());
    assert!(data["skill"]["scripts/review.py"].is_string());
    assert!(data["skill"]["references/handwriting.md"]
        .as_str()
        .unwrap()
        .contains("转写"));
    assert_eq!(
        data["skill"]["assets/review.html"]
            .as_str()
            .unwrap()
            .matches("__COLIB_REVIEW__")
            .count(),
        1
    );
    assert!(contents.len() < 8 * 1024 * 1024, "native installer limit");
    assert!(
        contents.encode_utf16().count() <= 2_097_152,
        "installed Windows updaters must parse the signed client.json before self-update"
    );
    assert!(data["skill"]["scripts/connection.sh"].is_string());
    assert!(data["skill"]["SKILL.md"]
        .as_str()
        .unwrap()
        .contains("{{member_id}}"));
    let digest = colib::core::auth::hash_token(&contents);
    for name in names {
        let mut body = String::new();
        archive
            .by_name(&name)
            .unwrap()
            .read_to_string(&mut body)
            .unwrap();
        assert!(!body.contains(&secret));
        if matches!(name.as_str(), "install.ps1" | "install.py") {
            assert!(body.contains(&digest));
        }
    }
    drop(archive);
    let before = fs::read(&out).unwrap();
    assert!(export_kit(&out, "https://a:b@colib.example.com", &overrides).is_err());
    fs::write(root.join("skill/bounty-review.md"), &secret).unwrap();
    assert!(export_kit(&out, "https://colib.example.com", &overrides).is_err());
    assert_eq!(before, fs::read(out).unwrap());
}

#[tokio::test]
async fn test_library_catalog_fast_path_and_invalid_replacement_preserve_original() {
    let tmp = TempDir::new().unwrap();
    let cfg = Arc::new(AppConfig::for_test(tmp.path().join("data")));
    init_vault(&cfg.vault_dir).unwrap();
    git::ensure_repo(&cfg.vault_dir, &cfg.git_branch, None).unwrap();
    let db = Db::open(&cfg.db_path).unwrap();
    let (member, _) = create_member(&db, "xavier", "Xavier", false, None).unwrap();
    rebuild_derived_files(&cfg.vault_dir, &db).unwrap();
    let graph = cfg.vault_dir.join("graph.json");
    let before = fs::read(&graph).unwrap();
    let service = CoreService::new(cfg.clone(), db, Arc::new(PromptStore::embedded()));
    let upload = tmp.path().join("upload.tmp");
    create_sample_pdf(&upload, 3, "Sample");
    let receipt = service
        .ingest_uploaded_pdf(
            &member,
            &upload,
            "Field Theory".into(),
            true,
            Some("lecture".into()),
        )
        .await
        .unwrap();
    assert_eq!(receipt.book_slug, "field-theory");
    let (first, second, third) = tokio::join!(
        service.slice_pdf_page("field-theory", 2),
        service.slice_pdf_page("field-theory", 2),
        service.slice_pdf_page("field-theory", 2)
    );
    let slice = first.unwrap();
    assert_eq!(slice, second.unwrap());
    assert_eq!(slice, third.unwrap());
    let cache = cfg.data_dir.join("tmp/pdf-cache/field-theory");
    assert_eq!(fs::read(cache.join("p2.pdf")).unwrap(), slice);
    assert!(!cache.join("p2.tmp").exists());
    let original = service
        .read_pdf_bytes("field-theory")
        .await
        .unwrap()
        .unwrap();
    let books = service.dashboard_overview().unwrap().books;
    assert_eq!(books.len(), 1);
    assert_eq!(books[0].pages, 3);
    assert_eq!(books[0].kind, "lecture");
    assert!(!books[0].updated.is_empty());
    assert!(fs::read_to_string(cfg.vault_dir.join("library/SHELF.md"))
        .unwrap()
        .contains("Field Theory"));

    fs::write(&upload, b"%PDF-1.4 damaged").unwrap();
    assert!(service
        .ingest_uploaded_pdf(&member, &upload, "Field Theory".into(), true, None)
        .await
        .is_err());
    assert!(!upload.exists());
    assert_eq!(
        original,
        service
            .read_pdf_bytes("field-theory")
            .await
            .unwrap()
            .unwrap()
    );
    assert_eq!(
        slice,
        service.slice_pdf_page("field-theory", 2).await.unwrap()
    );
    assert_eq!(
        service
            .pdf_view(None, Some("Theory"), Some(2), None)
            .unwrap()
            .page,
        2
    );

    // A broken, unrelated catalog must not delay or fail a known-ID preview.
    let broken = cfg.vault_dir.join("library/books/broken");
    fs::create_dir_all(&broken).unwrap();
    fs::write(broken.join("CATALOG.md"), [255, 253, 254]).unwrap();
    let view = service
        .pdf_view(Some("field-theory"), None, Some(4), None)
        .unwrap();
    assert_eq!(view.page, 3);
    assert_eq!(view.members.len(), 1);
    assert_eq!(view.updated, books[0].updated);

    create_sample_pdf(&upload, 1, "Revised");
    service
        .ingest_uploaded_pdf(
            &member,
            &upload,
            "Field Theory".into(),
            true,
            Some("lecture".into()),
        )
        .await
        .unwrap();
    assert!(service.slice_pdf_page("field-theory", 2).await.is_err());
    let updated = service.dashboard_overview().unwrap();
    assert_eq!(updated.books.len(), 1);
    assert_eq!(updated.books[0].pages, 1);
    assert_eq!(before, fs::read(graph).unwrap());
}

#[tokio::test]
async fn test_markdown_upload_is_private_and_uses_one_quota_only_at_wiki_confirmation() {
    let tmp = TempDir::new().unwrap();
    let mut cfg = AppConfig::for_test(tmp.path().join("data"));
    cfg.member_hourly_limit = 1;
    let vault = cfg.vault_dir.clone();
    init_vault(&vault).unwrap();
    let db = Db::open(&cfg.db_path).unwrap();
    let (member, token) = create_member(&db, "student", "Student", false, None).unwrap();
    assert!(serde_json::to_value(&member)
        .unwrap()
        .get("token_hash")
        .is_none());
    fs::write(vault.join("wiki/theory.md"), "# 理论\n\n[[待研究]]").unwrap();
    rebuild_derived_files(&vault, &db).unwrap();
    let graph = fs::read(vault.join("graph.json")).unwrap();
    let service = CoreService::new(Arc::new(cfg), db, Arc::new(PromptStore::embedded()));
    let app = build_router(service.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let note = "    line one\r\n    line two\r\n\r\n# 示例\r\n\r\n结果  \r\n";
    let upload = || {
        client.post(format!("{base}/api/upload")).bearer_auth(&token)
        .header("Content-Type","multipart/form-data; boundary=NoteTest")
        .body(format!("--NoteTest\r\nContent-Disposition: form-data; name=\"file\"; filename=\"lab.md\"\r\nContent-Type: text/markdown\r\n\r\n{note}\r\n--NoteTest\r\nContent-Disposition: form-data; name=\"note_date\"\r\n\r\n2020-02-29\r\n--NoteTest--\r\n")).send()
    };
    assert!(service.dashboard_overview().unwrap().activities.is_empty());
    let response = upload().await.unwrap();
    assert_eq!(response.status(), 202);
    let meta: Value = response.json().await.unwrap();
    assert!(service.dashboard_overview().unwrap().activities.is_empty());
    assert_eq!(fs::read(vault.join("graph.json")).unwrap(), graph);
    assert!(!vault.join("raw/student/2020/2020-02-29-lab.md").exists());
    let view = common::finish_upload(&service, &member, &meta, "lab").await;
    let path = view["impact"]["raw_path"].as_str().unwrap();
    assert_eq!(path, "raw/student/2020/2020-02-29-lab.md");
    assert_eq!(meta["note_date"], "2020-02-29");
    assert!(fs::read_to_string(vault.join(path))
        .unwrap()
        .ends_with(note));
    assert_eq!(
        service.read_raw_note_on_demand(path).unwrap().markdown,
        note
    );
    assert!(service
        .read_raw_note_on_demand("raw/../.git/config")
        .is_err());
    assert!(service
        .dashboard_overview()
        .unwrap()
        .activities
        .iter()
        .any(|a| a.target_path.as_deref() == Some("wiki/lab.md")));
    let published_graph = fs::read(vault.join("graph.json")).unwrap();
    assert_ne!(published_graph, graph);
    let limited = upload().await.unwrap();
    assert_eq!(limited.status(), 429);
    let seconds = limited.headers()["retry-after"]
        .to_str()
        .unwrap()
        .parse::<u64>()
        .unwrap();
    assert!((1..=3601).contains(&seconds));
    assert_eq!(
        limited.json::<Value>().await.unwrap()["retry_after_seconds"],
        seconds
    );
    let req = json!({"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"commit",
        "arguments":{"raw":{"title":"more","content":"another note"},"wiki_updates":[{"slug":"more","tags":["甲","乙","丙","丁"],"markdown_body":"# 另一篇"}]}}});
    let reply = process_stdio_line(&service, &member, &req.to_string())
        .await
        .unwrap();
    let error = &reply["result"]["structuredContent"];
    assert_eq!(error["error_code"], "rate_limited");
    assert!((1..=seconds).contains(&error["retry_after_seconds"].as_u64().unwrap()));
    assert_eq!(fs::read(vault.join("graph.json")).unwrap(), published_graph);
    let dashboard_path = vault.join("dashboard-data.json");
    let mut external: Value = serde_json::from_slice(&fs::read(&dashboard_path).unwrap()).unwrap();
    external["activities"][0]["summary"] = json!("外部刷新后的活动");
    fs::write(dashboard_path, external.to_string()).unwrap();
    assert_eq!(
        service.dashboard_overview().unwrap().activities[0].summary,
        "外部刷新后的活动"
    );
    server.abort();
}

#[tokio::test]
async fn test_large_pdf_streaming_and_cancelled_uploads() {
    let tmp = TempDir::new().unwrap();
    let cfg = Arc::new(AppConfig::for_test(tmp.path().join("data")));
    init_vault(&cfg.vault_dir).unwrap();
    git::ensure_repo(&cfg.vault_dir, &cfg.git_branch, None).unwrap();
    let db = Db::open(&cfg.db_path).unwrap();
    let (_, token) = create_member(&db, "conway", "Conway", true, None).unwrap();
    let service = CoreService::new(cfg.clone(), db, Arc::new(PromptStore::embedded()));
    let app = build_router(service.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let request = |body: Vec<u8>| {
        client
            .post(format!("{base}/api/upload"))
            .bearer_auth(&token)
            .header(
                "Content-Type",
                "multipart/form-data; boundary=ColibBoundary",
            )
            .body(body)
            .send()
    };

    let path = tmp.path().join("stream.pdf");
    create_sample_pdf(&path, 8, &"Example ".repeat(2600));
    let bytes = fs::read(&path).unwrap();
    assert!(bytes.len() > 128 * 1024);
    let header="--ColibBoundary\r\nContent-Disposition: form-data; name=\"file\"; filename=\"course.pdf\"\r\nContent-Type: application/pdf\r\n\r\n";
    let mut file = header.as_bytes().to_vec();
    file.extend(&bytes);
    let title = r#"波动讲义 "第一课" 与 \nabla"#;
    let end=format!("\r\n--ColibBoundary\r\nContent-Disposition: form-data; name=\"title\"\r\n\r\n{title}\r\n--ColibBoundary\r\nContent-Disposition: form-data; name=\"kind\"\r\n\r\nlecture\r\n--ColibBoundary--\r\n");
    let mut truncated = file.clone();
    truncated.extend_from_slice(
        b"\r\n--ColibBoundary\r\nContent-Disposition: form-data; name=\"title\"\r\n\r\nbroken",
    );
    assert!(request(truncated).await.unwrap().status().is_client_error());
    let mut duplicate = file.clone();
    duplicate.extend_from_slice(b"\r\n");
    duplicate.extend(&file);
    duplicate.extend_from_slice(end.as_bytes());
    assert_eq!(request(duplicate).await.unwrap().status(), 400);
    let tmp_dir = cfg.data_dir.join("tmp");
    let leftovers = || {
        fs::read_dir(&tmp_dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("upload-"))
            .count()
    };
    assert_eq!(leftovers(), 0);
    assert!(service.list_books().unwrap().is_empty());

    file.extend_from_slice(end.as_bytes());
    let resp = request(file).await.unwrap();
    assert_eq!(resp.status(), 201);
    let result: Value = resp.json().await.unwrap();
    let id = result["book_slug"].as_str().unwrap();
    let books = service.list_books().unwrap();
    assert_eq!(books[0].title, title);
    assert_eq!(books[0].kind, "lecture");
    assert!(chrono::DateTime::parse_from_rfc3339(&books[0].updated).is_ok());
    assert_eq!(leftovers(), 0);

    let url = format!("{base}/api/books/{id}/pdf");
    let head = client.head(&url).bearer_auth(&token).send().await.unwrap();
    assert_eq!(head.status(), 200);
    assert_eq!(head.headers()["content-length"], bytes.len().to_string());
    let saved = client.get(&url).bearer_auth(&token).send().await.unwrap();
    assert_eq!(saved.content_length(), Some(bytes.len() as u64));
    assert_eq!(saved.headers()["cache-control"], "private, no-store");
    assert_eq!(saved.bytes().await.unwrap().as_ref(), bytes);
    server.abort();
}

#[tokio::test]
async fn test_catalogue_paging_qualified_search_and_detail_targets_are_read_only() {
    use colib::core::vault::write_book_catalog;
    let tmp = TempDir::new().unwrap();
    let cfg = Arc::new(AppConfig::for_test(tmp.path().join("data")));
    init_vault(&cfg.vault_dir).unwrap();
    let db = Db::open_in_memory().unwrap();
    let (user, _) = create_member(&db, "xavier", "Xavier", false, None).unwrap();
    let mut log = String::from("# 悬赏\n\n## 待解\n\n");
    for n in 1..=25 {
        write_book_catalog(
            &cfg.vault_dir,
            &format!("field-{n:02}"),
            &format!("电磁学讲义 第{n:02}讲"),
            "xavier",
            20,
            "lecture",
            &[],
        )
        .unwrap();
        log.push_str(&format!(
            "- [ ] **Q-{n:03}** | @conway | 2026-12-13 | 讲义 {n} | 问题 {n}，请参考 Q-012\n"
        ));
    }
    let path = cfg.vault_dir.join("wiki/OPEN_QUESTIONS.md");
    fs::write(&path, &log).unwrap();
    rebuild_derived_files(&cfg.vault_dir, &db).unwrap();
    // A single corrupt unrelated source is never needed for queries against the saved catalogue.
    let broken = cfg.vault_dir.join("library/books/broken");
    fs::create_dir_all(&broken).unwrap();
    fs::write(broken.join("CATALOG.md"), [0xff]).unwrap();
    let service = CoreService::new(cfg.clone(), db, Arc::new(PromptStore::embedded()));
    let rpc = |name: &str, args: Value| {
        let line=json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":args}}).to_string();
        let (s, u) = (service.clone(), user.clone());
        async move { process_stdio_line(&s, &u, &line).await.unwrap()["result"].clone() }
    };
    let all = rpc("locate", json!({"view":"books"})).await;
    assert_eq!(
        all["structuredContent"]["books"].as_array().unwrap().len(),
        25
    );
    let first = rpc(
        "locate",
        json!({"view":"books","queries":["Lecture","电动力学"]}),
    )
    .await;
    let first = &first["structuredContent"];
    assert_eq!(first["books"].as_array().unwrap().len(), 8);
    assert_eq!(first["total"], 25);
    assert_eq!(first["next_offset"], 8);
    let second = rpc(
        "locate",
        json!({"view":"books","queries":["LECTURE"],"offset":first["next_offset"],"limit":2}),
    )
    .await;
    assert_eq!(second["structuredContent"]["books"][0]["id"], "field-09");
    assert_eq!(second["structuredContent"]["next_offset"], 10);
    let empty = rpc("locate", json!({"view":"books","queries":["无关书目"]})).await;
    assert_eq!(empty["structuredContent"]["total"], 0);
    assert!(empty["structuredContent"]["next_offset"].is_null());

    let mixed = rpc(
        "locate",
        json!({"view":"books","queries":["ＦＩＥＬＤ－０９ 电磁学 课件 @xavier"]}),
    )
    .await;
    assert_eq!(mixed["structuredContent"]["total"], 1);
    assert_eq!(mixed["structuredContent"]["books"][0]["id"], "field-09");
    let one = rpc("locate", json!({"view":"bounties","queries":["q-012"]})).await;
    assert_eq!(one["structuredContent"]["total"], 1);
    assert_eq!(one["structuredContent"]["bounties"][0]["id"], "Q-012");
    let reply = rpc("dashboard", json!({"view":"bounties","bounty_id":"q-012"})).await;
    assert_eq!(reply["structuredContent"]["focus_bounty_id"], "Q-012");
    assert_eq!(reply["structuredContent"]["mode"], "bounties");
    let none = rpc("dashboard", json!({"view":"bounties","bounty_id":"Q-099"})).await;
    assert_eq!(none["isError"], true);
    let lib = rpc(
        "dashboard",
        json!({"view":"library","query":" 电磁学 讲义 "}),
    )
    .await;
    assert_eq!(lib["structuredContent"]["mode"], "library");
    assert_eq!(lib["structuredContent"]["search_query"], "电磁学 讲义");
    let summary = rpc("dashboard", json!({"view":"overview"})).await;
    assert!(summary["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("25 份馆藏"));
    assert!(!summary["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("第25讲"));
    assert_eq!(fs::read_to_string(&path).unwrap(), log);
    assert!(service.get_member_focus("xavier").unwrap().is_none());

    let today = chrono::Utc::now().date_naive().to_string();
    fs::write(&path,format!("- [x] **Q-099** | @conway | 2020-01-05 | solved:@xavier | claimed:@xavier,@yukawa | solved_at:{today}T10:00:00Z | review:教材第三节 |  | 静电唯一性问题\n")).unwrap();
    let topics = service.find_study_peers(Some("静电唯一性"), 7).unwrap();
    assert_eq!(topics.len(), 1);
    assert_eq!(topics[0].peers.len(), 1);
    let reviewer = &topics[0].peers[0];
    assert_eq!(reviewer.member_id, "xavier");
    assert_eq!(reviewer.last_active, today);
    assert_eq!(reviewer.recent_items, ["已验收 Q-099"]);
}

#[test]
fn test_exact_cited_exercises_names_and_incremental_search() {
    use colib::core::lookup::Filter;
    let db = Db::open_in_memory().unwrap();
    let tmp = TempDir::new().unwrap();
    let vault = tmp.path();
    init_vault(vault).unwrap();
    for (slug, title, tag, exercise) in [
        ("gauss", "高斯定律", "Gauss's law", "2.11"),
        ("long", "无限长线电荷", "line integral", "2.111"),
        ("plane", "方向与平面", "surface integral", "3.3"),
        ("other", "算术", "integral", "3.33"),
    ] {
        let text=format!("---\ntags: [\"{tag}\"]\nsources: [raw/{slug}/one.md]\ncitations: [\"《Introduction to Electrodynamics - David J. Griffiths》第 4 版 习题 {exercise}（页码略）\"]\n---\n# {title}\n\n正文");
        fs::write(vault.join(format!("wiki/{slug}.md")), text).unwrap();
    }
    rebuild_derived_files(vault, &db).unwrap();
    let find = |term: &str| db.search_wiki_terms(&[term.into()], 8).unwrap();
    for q in ["Gauss law", "Gauss’s law", "Gauss's law"] {
        assert_eq!(find(q)[0].slug, "gauss");
    }
    for q in [
        "习题 2.11",
        "Griffiths 2.11",
        "Griffiths 第 2.11 题",
        "Griffiths 第4版 习题2.11",
    ] {
        let rows = find(q);
        assert_eq!(rows.len(), 1, "{q}");
        assert_eq!(rows[0].slug, "gauss");
        assert_eq!(rows[0].matched_citations.len(), 1);
    }
    for q in [
        "习题 2.1111",
        "Griffiths 99.999",
        "Griffiths 第5版 习题 2.11",
        "Feynman 2.11",
    ] {
        assert!(find(q).is_empty(), "{q}");
    }
    assert_eq!(find("line integral").len(), 1);
    assert_eq!(find("surface integral").len(), 1);
    assert_eq!(
        db.search_filtered(
            &["integral".into()],
            10,
            Filter {
                source: Some("raw/plane/"),
                exclude_tags: &[]
            }
        )
        .unwrap()[0]
            .slug,
        "plane"
    );
    assert!(db
        .search_filtered(
            &["高斯定律".into()],
            10,
            Filter {
                source: None,
                exclude_tags: &["gauss law".into()]
            }
        )
        .unwrap()
        .is_empty());
    fs::remove_file(vault.join("wiki/gauss.md")).unwrap();
    fs::write(vault.join("wiki/plane.md"), "# 新标题\n\n参见 [[new-gap]]").unwrap();
    rebuild_derived_files(vault, &db).unwrap();
    assert!(find("Gauss law").is_empty());
    assert!(find("习题 2.11").is_empty());
    assert!(find("surface integral").is_empty());
    assert_eq!(find("新标题")[0].slug, "plane");
    assert_eq!(find("line integral")[0].slug, "long");
    assert_eq!(db.find_wiki_gaps().unwrap()[0].slug, "new-gap");
}

#[test]
fn mixed_scripts_require_all_fragments_in_one_wiki() {
    use colib::core::lookup::Filter;
    let tmp = TempDir::new().unwrap();
    let vault = tmp.path();
    init_vault(vault).unwrap();
    let db = Db::open_in_memory().unwrap();
    for (slug, title, body) in [
        (
            "images",
            "镜像法",
            "汉克尔变换，参阅 [原稿所引](https://example.org/HankelTransform.html)",
        ),
        ("only-english", "Hankel matrix", "这是一种矩阵。"),
        ("only-chinese", "变换", "傅里叶变换"),
        ("chains", "从秩到 Jordan 分解", "用链给出构造"),
        ("direct", "Hankel 变换", "直接命中"),
        ("qr", "QR", "正交三角分解"),
        ("only-qr", "QR", "数值线性代数"),
    ] {
        fs::write(
            vault.join(format!("wiki/{slug}.md")),
            format!(
                "---\ntags: [\"{title}\"]\nsources: [raw/{slug}/note.md]\n---\n# {title}\n\n{body}"
            ),
        )
        .unwrap();
    }
    rebuild_derived_files(vault, &db).unwrap();
    for term in ["Hankel 变换", "hankel变换", "变换 HANKEL", "Hankel-变换"] {
        let found = db.search_wiki_terms(&[term.into()], 8).unwrap();
        assert_eq!(found.len(), 2, "{term}: {found:?}");
        assert!(found
            .iter()
            .any(|r| r.slug == "images" && r.snippet.contains("汉克尔变换")));
        if term == "Hankel 变换" {
            assert_eq!(found[0].slug, "direct");
        }
    }
    let one = db
        .search_filtered(
            &["Hankel变换".into()],
            8,
            Filter {
                source: Some("raw/images/"),
                exclude_tags: &[],
            },
        )
        .unwrap();
    assert_eq!(one.len(), 1);
    assert_eq!(one[0].slug, "images");
    for term in ["QR分解", "qr 分解", "分解 QR"] {
        let found = db.search_wiki_terms(&[term.into()], 8).unwrap();
        assert_eq!(found.len(), 1, "{term}: {found:?}");
        assert_eq!(found[0].slug, "qr");
    }
    assert!(db
        .search_wiki_terms(&["Hankel 积分".into()], 8)
        .unwrap()
        .is_empty());
    assert_eq!(
        db.search_wiki_terms(&["Jordan链".into()], 8).unwrap()[0].slug,
        "chains"
    );
}

#[tokio::test]
async fn markdown_bounties_lazy_author_edits_and_review_versions() {
    use colib::core::db::MemberRecord;
    async fn call(s: &CoreService, actor: &MemberRecord, name: &str, args: Value) -> Value {
        let input = json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":name,"arguments":args}});
        let res = process_stdio_line(s, actor, &input.to_string())
            .await
            .unwrap();
        assert!(res["result"].is_object(), "{res}");
        res["result"]["structuredContent"].clone()
    }
    let tmp = TempDir::new().unwrap();
    let cfg = AppConfig::for_test(tmp.path().join("data"));
    let vault = &cfg.vault_dir;
    init_vault(vault).unwrap();
    git::ensure_repo(vault, &cfg.git_branch, None).unwrap();
    fs::write(vault.join("wiki/OPEN_QUESTIONS.md"),"# 问题\n\n## 待解\n\n- [ ] **Q-005** | @conway | 2026-12-17 | reward:coffee | 待关联出处 | 保留的旧题\n").unwrap();
    let solution = "# 解答\n\n答案";
    fs::write(vault.join("wiki/solution.md"), solution).unwrap();
    let db = Db::open_in_memory().unwrap();
    let (author, _) = create_member(&db, "conway", "Conway", false, None).unwrap();
    let (other, _) = create_member(&db, "xavier", "Xavier", true, None).unwrap();
    rebuild_derived_files(vault, &db).unwrap();
    let s = CoreService::new(Arc::new(cfg.clone()), db, Arc::new(PromptStore::embedded()));
    let body="## 分段证明\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n$V=0$，参见 [[solution|解答]]\n\n- [ ] **Q-999** | @x | 不应解析";
    let open = call(
        &s,
        &author,
        "app_open_bounty",
        json!({"title":"新题","markdown_body":body.replace('\n',"\r\n")}),
    )
    .await;
    assert_eq!(open["bounty_id"], "Q-006", "{open}");
    assert!(!open.to_string().contains("分段证明"));
    assert_eq!(s.list_bounties().unwrap().len(), 2);
    let path = vault.join("bounties/Q-006.md");
    assert_eq!(fs::read_to_string(&path).unwrap(), body);
    let lookup = |id: &str| json!({"view":"bounties","queries":[id]});
    let list = call(&s, &other, "locate", json!({"view":"bounties"})).await;
    assert!(!list.to_string().contains("分段证明"));
    let detail = call(&s, &other, "locate", lookup("q-006")).await;
    assert_eq!(detail["bounties"][0]["markdown_body"], body);
    assert_eq!(detail["bounties"][0]["body_revision"], 1);
    assert_eq!(
        call(&s, &other, "locate", lookup("Ｑ－００６")).await["bounties"][0]["markdown_body"],
        body
    );
    let app = call(
        &s,
        &other,
        "app_bounty",
        json!({"action":"detail","bounty_id":"Q-006"}),
    )
    .await;
    assert_eq!(app["bounty"], detail["bounties"][0]);
    let sha = &app["bounty"]["body_sha"];
    assert!(sha.is_string());
    let edit = |id: &str, body: &str, sha: &str| json!({"action":"edit","bounty_id":id,"markdown_body":body,"body_sha":sha});
    let first = edit("Q-005", "## 补充旧题", "");
    assert_eq!(
        call(&s, &other, "app_bounty", first.clone()).await["error_code"],
        "permission_denied"
    );
    assert!(!vault.join("bounties/Q-005.md").exists());
    let changed = call(&s, &author, "commit", json!({"bounty":first})).await;
    assert_eq!(changed["bounty_id"], "Q-005");
    assert_eq!(
        s.bounty_status("Q-005").await.unwrap().reward.as_deref(),
        Some("coffee")
    );
    assert_eq!(
        call(&s, &author, "app_bounty", first).await["error_code"],
        "body_changed"
    );
    let claim = call(
        &s,
        &other,
        "app_bounty",
        json!({"action":"claim","bounty_id":"Q-006"}),
    )
    .await;
    assert_eq!(claim["bounty"]["status"], "claimed");
    let mut review = json!({"bounty":{"action":"review","bounty_id":"Q-006","verdict":"pass","resolution":"依据充分","solution_slug":"solution","solution_sha":colib::core::vault::content_sha256(solution)}});
    assert_eq!(
        call(&s, &other, "commit", review.clone()).await["error_code"],
        "body_changed"
    );
    review["bounty"]["body_sha"] = sha.clone();
    let passed = call(&s, &other, "commit", review.clone()).await;
    assert_eq!(passed["bounty_id"], "Q-006", "{passed}");
    let ready = s.bounty_status("Q-006").await.unwrap();
    assert_eq!(ready.status, "reviewed");
    let old_review = ready.assessment.unwrap().id;
    let update = edit("Q-006", "已修订", sha.as_str().unwrap());
    let saved = call(&s, &author, "app_bounty", update.clone()).await;
    assert_eq!(saved["bounty"]["status"], "claimed");
    assert_eq!(saved["bounty"]["assessment"]["stale"], true);
    assert_eq!(saved["bounty"]["body_revision"], 2);
    assert_eq!(
        call(&s, &author, "app_bounty", update).await["error_code"],
        "body_changed"
    );
    assert_eq!(
        call(&s, &other, "commit", review).await["error_code"],
        "body_changed"
    );
    assert!(s
        .archive_bounty(&author, "Q-006", &old_review)
        .await
        .is_err());
    let inbox = s.db.inbox("xavier", None, false).unwrap();
    assert!(inbox
        .items
        .unwrap()
        .iter()
        .any(|n| n.kind == "edit" && n.target == "Q-006"));
    for invalid in ["\0hidden".into(), " ".into(), "界".repeat(22000)] {
        assert_eq!(
            call(
                &s,
                &author,
                "app_open_bounty",
                json!({"title":"Bad","markdown_body":invalid})
            )
            .await["error_code"],
            "invalid_bounty_body"
        );
    }
    assert_eq!(fs::read_to_string(&path).unwrap(), "已修订");
    assert!(!fs::read_to_string(vault.join("dashboard-data.json"))
        .unwrap()
        .contains("已修订"));
    assert!(s
        .db
        .search_wiki_terms(&["已修订".into()], 8)
        .unwrap()
        .is_empty());
    fs::write(path, "外部修改").unwrap();
    assert!(s.bounty_detail("Q-006").await.is_err());
}

#[test]
fn archived_heatmap_retains_note_targets_beyond_the_activity_limit() {
    let tmp = TempDir::new().unwrap();
    let vault = tmp.path();
    init_vault(vault).unwrap();
    let db = Db::open_in_memory().unwrap();
    let raw = vault.join("raw/xavier/2001");
    fs::create_dir_all(&raw).unwrap();
    for day in 0..122 {
        let date =
            chrono::NaiveDate::from_ymd_opt(2001, 1, 1).unwrap() + chrono::Duration::days(day);
        fs::write(raw.join(format!("{date}-field.md")), "# 原稿").unwrap();
    }
    let oldest = "raw/xavier/2001/2001-01-01-field.md";
    fs::write(
        vault.join("wiki/field.md"),
        format!("---\nsources: [{oldest}]\nupdated: '2001-01-01'\n---\n# 电场"),
    )
    .unwrap();
    let mut dash = rebuild_derived_files(vault, &db).unwrap();
    assert_eq!(dash.activities.len(), 120);
    assert_eq!(dash.earlier_days.len(), 122);
    assert_eq!(
        dash.earlier_days[0].entries[0].target_path.as_deref(),
        Some("wiki/field.md")
    );
    assert_eq!(
        dash.earlier_days[1].entries[0].target_path.as_deref(),
        Some("raw/xavier/2001/2001-01-02-field.md")
    );
    dash.today.clear();
    colib::core::vault::refresh_dashboard_activity(&mut dash, &db).unwrap();
    assert_eq!(dash.earlier_days.len(), 122);
    assert_eq!(
        dash.earlier_days[0].entries[0].target_path.as_deref(),
        Some("wiki/field.md")
    );
}

#[tokio::test]
async fn historical_notes_replay_on_their_own_day_without_rewriting_the_audit_clock() {
    use chrono::{Duration, Utc};
    let tmp = TempDir::new().unwrap();
    let cfg = Arc::new(AppConfig::for_test(tmp.path().join("data")));
    let vault = &cfg.vault_dir;
    init_vault(vault).unwrap();
    git::ensure_repo(vault, &cfg.git_branch, None).unwrap();
    let open = || {
        CoreService::new(
            cfg.clone(),
            Db::open(&cfg.db_path).unwrap(),
            Arc::new(PromptStore::embedded()),
        )
    };
    let s = open();
    let (owner, _) = create_member(&s.db, "xavier", "Xavier", false, None).unwrap();
    let call = |args: Value| {
        json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"commit","arguments":args}}).to_string()
    };
    let today = Utc::now().date_naive();
    let recent = (today - Duration::days(19)).to_string();
    let first = json!({"request_id":"recent","raw":{"title":"field","content":"# 电场\r\n原文  \r\n","note_date":recent},
        "wiki_updates":[{"slug":"field","tags":["电场","场","electric","field"],"markdown_body":"# 电场\n\n[[potential]] {{colib:raw-citation}}"}]});
    let committed = process_stdio_line(&s, &owner, &call(first.clone()))
        .await
        .unwrap();
    let receipt = &committed["result"]["structuredContent"];
    assert_eq!(receipt["note_date"], recent, "{committed}");
    let path = format!("raw/xavier/{}/{recent}-field.md", &recent[..4]);
    assert_eq!(receipt["raw_path"], path);
    let raw = fs::read_to_string(vault.join(&path)).unwrap();
    assert!(
        raw.ends_with("# 电场\r\n原文  \r\n") && raw.contains(&format!("updated: \"{recent}\""))
    );
    let hash = receipt["commit_hash"].as_str().unwrap();
    let job = s.db.find_job_by_commit(hash).unwrap().unwrap();
    assert!(job.created_at.starts_with(&today.to_string()));
    let wiki = vault.join("wiki/field.md");
    let citation = format!("[@xavier, {recent} · {path}]");
    assert!(fs::read_to_string(&wiki).unwrap().contains(&citation));
    let check = |dash: colib::core::vault::DashboardData| {
        assert_eq!(dash.heatmap.len(), 252);
        assert!(dash.heatmap.last().unwrap().entries.is_empty());
        assert_eq!(
            dash.heatmap
                .iter()
                .find(|d| d.date == recent)
                .unwrap()
                .entries
                .len(),
            1
        );
        assert_eq!(dash.graph.nodes.len(), 2);
        for n in &dash.graph.nodes {
            assert_eq!(n.updated_at.as_deref(), Some(recent.as_str()));
        }
        assert_eq!(dash.activities[0].date, recent);
    };
    check(s.dashboard_overview().unwrap());
    let older = "2020-02-29";
    let merged = json!({"raw":{"title":"field","content":"另一份推导","note_date":older},
      "wiki_updates":[{"slug":"field","tags":["电场","场","electric","field"],"sources":[path],
      "base_sha":receipt["wiki_pages"][0]["base_sha"],
      "markdown_body":format!("# 电场\n\n[[potential]] {citation}\n\n另解 {{{{colib:raw-citation}}}}")}]});
    let result = s
        .commit_knowledge(&owner, serde_json::from_value(merged).unwrap())
        .await
        .unwrap();
    assert_eq!(
        result.raw_path.as_deref(),
        Some("raw/xavier/2020/2020-02-29-field.md")
    );
    assert!(fs::read_to_string(&wiki)
        .unwrap()
        .contains("[@xavier, 2020-02-29 · raw/xavier/2020/2020-02-29-field.md]"));
    assert_eq!(
        s.db.get_wiki_node("field").unwrap().unwrap().updated,
        recent
    );
    // The fast path for raw-only notes also retains years outside 36 weeks.
    let old = json!({"raw":{"title":"archive","content":"更早的笔记","note_date":"2018-12-31"}});
    s.commit_knowledge(&owner, serde_json::from_value(old).unwrap())
        .await
        .unwrap();
    let history = s.dashboard_update(false).unwrap().earlier_days;
    assert_eq!(
        history.iter().map(|d| d.date.as_str()).collect::<Vec<_>>(),
        ["2018-12-31", older]
    );
    drop(s);
    let s = open();
    let mut bad_retry = first.clone();
    bad_retry["raw"]["note_date"] = json!(older);
    for (key, code) in [
        ("recent", "request_id_conflict"),
        ("retry", "note_date_conflict"),
    ] {
        bad_retry["request_id"] = json!(key);
        let reply = process_stdio_line(&s, &owner, &call(bad_retry.clone()))
            .await
            .unwrap();
        assert_eq!(reply["result"]["structuredContent"]["error_code"], code);
    }
    let replay = process_stdio_line(&s, &owner, &call(first)).await.unwrap();
    assert_eq!(&replay["result"]["structuredContent"], receipt);
    assert_eq!(fs::read_to_string(vault.join(path)).unwrap(), raw);
    let rebuilt = rebuild_derived_files(vault, &s.db).unwrap();
    assert_eq!(
        serde_json::to_value(&rebuilt.earlier_days).unwrap(),
        serde_json::to_value(history).unwrap()
    );
    for node in &rebuilt.graph.nodes {
        assert_eq!(node.created_at.as_deref(), Some(older));
        assert_eq!(node.active_dates, [older, recent.as_str()]);
    }
    check(rebuilt);
    check(s.dashboard_overview().unwrap());
}

#[tokio::test]
async fn invalid_or_misplaced_note_dates_fail_before_writing() {
    let tmp = TempDir::new().unwrap();
    let cfg = Arc::new(AppConfig::for_test(tmp.path().join("data")));
    init_vault(&cfg.vault_dir).unwrap();
    let s = CoreService::new(
        cfg,
        Db::open_in_memory().unwrap(),
        Arc::new(PromptStore::embedded()),
    );
    let (member, _) = create_member(&s.db, "student", "Student", false, None).unwrap();
    let mut cases = vec![
        json!({"note_date":"2000-01-02","raw":{"title":"a","content":"b"}}),
        json!({"wiki_updates":[{"note_date":"2000-01-02"}]}),
    ];
    for date in [
        json!(""),
        json!("0000-01-01"),
        json!("2021-02-29"),
        json!("2020-2-09"),
        json!("9999-12-31"),
        json!("2020-01-01 "),
        json!("2020-01-01T00:00:00Z"),
        json!("../../path"),
        json!(null),
        json!(20201231),
    ] {
        cases.push(json!({"raw":{"title":"a","content":"b","note_date":date},
            "wiki_updates":[{"slug":"test","tags":["甲","乙","丙","丁"],"markdown_body":"# 核对日期"}]}));
    }
    let before = s.db.revisions().unwrap();
    for args in cases {
        let request = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"commit","arguments":args}});
        let response = process_stdio_line(&s, &member, &request.to_string())
            .await
            .unwrap();
        assert_eq!(
            response["result"]["structuredContent"]["error_code"], "invalid_note_date",
            "{response}"
        );
    }
    assert_eq!(before, s.db.revisions().unwrap());
    assert!(s.db.list_recent_jobs(10).unwrap().is_empty());
    assert!(!s.config.vault_dir.join("raw/student").exists());
}

#[tokio::test]
async fn test_retry_receipts_survive_restart_and_patches_skip_graph() {
    let tmp = TempDir::new().unwrap();
    let cfg = Arc::new(AppConfig::for_test(tmp.path().join("data")));
    init_vault(&cfg.vault_dir).unwrap();
    let open = || {
        CoreService::new(
            cfg.clone(),
            Db::open(&cfg.db_path).unwrap(),
            Arc::new(PromptStore::embedded()),
        )
    };
    let s = open();
    let (owner, _) = create_member(&s.db, "test1", "Test", true, None).unwrap();
    let (peer, _) = create_member(&s.db, "test2", "Peer", false, None).unwrap();
    let input = json!({"raw":{"title":"draft","content":"original text"},
        "wiki_updates":[{"slug":"magnetic","tags":["电磁","场","magnetic","field"],"markdown_body":"# 磁场\n\n{{colib:raw-citation}}"}]});
    let before = s.db.revisions().unwrap();
    let first = s
        .commit_identified(
            &owner,
            serde_json::from_value(input.clone()).unwrap(),
            Some("batch-1".into()),
        )
        .await
        .unwrap();
    let revision = s.db.revisions().unwrap();
    assert_ne!(before.graph, revision.graph);
    assert!(s.get_member_focus(&owner.id).unwrap().is_none());
    drop(s);
    let s = open();
    let second = s
        .commit_identified(
            &owner,
            serde_json::from_value(input.clone()).unwrap(),
            Some("batch-1".into()),
        )
        .await
        .unwrap();
    assert_eq!(first.commit_hash, second.commit_hash);
    assert_eq!(first.raw_path, second.raw_path);
    assert!(s.db.receipt(&peer.id, "batch-1", None).unwrap().is_none());
    let dup = json!({"raw":input["raw"]});
    let attempt = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"commit",
        "arguments":{"raw":input["raw"],"request_id":"batch-1"}}});
    let rejected = process_stdio_line(&s, &owner, &attempt.to_string())
        .await
        .unwrap();
    assert_eq!(
        rejected["result"]["structuredContent"]["error_code"],
        "request_id_conflict"
    );
    assert!(s
        .commit_identified(
            &owner,
            serde_json::from_value(dup.clone()).unwrap(),
            Some("batch-1".into())
        )
        .await
        .is_err());
    let reused = s
        .commit_knowledge(&owner, serde_json::from_value(dup.clone()).unwrap())
        .await
        .unwrap();
    assert!(reused.raw_reused);
    assert_eq!(reused.raw_path, first.raw_path);
    assert_eq!(s.db.revisions().unwrap(), revision);
    let other = s
        .commit_knowledge(&peer, serde_json::from_value(dup).unwrap())
        .await
        .unwrap();
    assert_ne!(other.raw_path, first.raw_path);
    let updated = s
        .archive_raw_markdown(&owner, "draft".into(), "more".into(), "note".into())
        .await
        .unwrap();
    assert_ne!(Some(updated.raw_path), first.raw_path);
    let sync = |revision: &colib::core::live::Revisions| {
        json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
        "params":{"name":"app_sync","arguments":{"since":revision}}})
        .to_string()
    };
    let response = process_stdio_line(&s, &owner, &sync(&revision))
        .await
        .unwrap();
    let sc = &response["result"]["structuredContent"];
    assert!(sc["patch"]["activities"].is_array());
    assert!(sc["patch"].get("graph").is_none());
    let response = process_stdio_line(&s, &owner, &sync(&s.db.revisions().unwrap()))
        .await
        .unwrap();
    assert!(response["result"]["structuredContent"]
        .get("patch")
        .is_none());
    let response = process_stdio_line(&s, &owner, &sync(&before))
        .await
        .unwrap();
    assert_eq!(
        response["result"]["structuredContent"]["patch"]["graph"]["nodes"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let old = s.db.revisions().unwrap();
    Db::open(&cfg.db_path)
        .unwrap()
        .invalidate_dashboard()
        .unwrap();
    let response = process_stdio_line(&s, &owner, &sync(&old)).await.unwrap();
    let patch = &response["result"]["structuredContent"]["patch"];
    assert!(patch["graph"]["nodes"].is_array() && patch["books"].is_array());

    let refresh = json!({"jsonrpc":"2.0","id":2,"method":"tools/call",
        "params":{"name":"app_sync","arguments":{"since":s.db.revisions().unwrap(),"inbox_cursor":"0-0","force":true}}});
    let response = process_stdio_line(&s, &owner, &refresh.to_string())
        .await
        .unwrap();
    assert!(response["result"]["structuredContent"]["inbox"]["items"].is_array());
}

#[test]
fn test_filtered_gaps_show_only_matching_wiki_referrers() {
    use colib::core::lookup::Filter;
    let tmp = TempDir::new().unwrap();
    let cfg = Arc::new(AppConfig::for_test(tmp.path().join("data")));
    init_vault(&cfg.vault_dir).unwrap();
    let s = CoreService::new(
        cfg.clone(),
        Db::open_in_memory().unwrap(),
        Arc::new(PromptStore::embedded()),
    );
    for slug in ["gauss", "maxwell"] {
        let source=format!("---\ntags: [{slug}]\nlinks: [missing]\nsources: [raw/{slug}/one.md]\n---\n# {slug}\n\n[[missing]]");
        fs::write(cfg.vault_dir.join(format!("wiki/{slug}.md")), source).unwrap();
    }
    rebuild_derived_files(&cfg.vault_dir, &s.db).unwrap();
    let directory = s
        .locate_filtered(
            None,
            5,
            Filter {
                source: Some("raw/gauss/"),
                exclude_tags: &[],
            },
        )
        .unwrap();
    assert_eq!(directory.entries.len(), 1);
    assert_eq!(directory.gaps[0].referenced_by, ["gauss"]);
    let found = s
        .locate_filtered(
            Some(&["missing".into()]),
            5,
            Filter {
                source: None,
                exclude_tags: &["gauss".into()],
            },
        )
        .unwrap();
    assert_eq!(found.gaps[0].referenced_by, ["maxwell"]);
    let empty = s
        .locate_filtered(
            None,
            5,
            Filter {
                source: Some("raw/other/"),
                exclude_tags: &[],
            },
        )
        .unwrap();
    assert!(empty.entries.is_empty() && empty.gaps.is_empty());
}

#[tokio::test]
async fn test_manual_pdf_grants_are_single_use_scoped_and_cannot_replace() {
    let tmp = TempDir::new().unwrap();
    let cfg = Arc::new(AppConfig::for_test(tmp.path().join("data")));
    init_vault(&cfg.vault_dir).unwrap();
    let s = CoreService::new(
        cfg.clone(),
        Db::open_in_memory().unwrap(),
        Arc::new(PromptStore::embedded()),
    );
    let (user, _) = create_member(&s.db, "test", "Test", false, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let app = build_router(s.clone());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let page = client.get(format!("{base}/upload")).send().await.unwrap();
    assert_eq!(page.status(), 200);
    assert!(page.headers()["cache-control"]
        .to_str()
        .unwrap()
        .contains("no-store"));
    let tool = json!({"jsonrpc":"2.0","id":"grant","method":"tools/call",
        "params":{"name":"app_upload","arguments":{"page":true}}});
    let data = process_stdio_line(&s, &user, &tool.to_string())
        .await
        .unwrap();
    let start = data["result"]["_meta"]["upload_grant"].as_str().unwrap();
    assert!(!data["result"]["structuredContent"]
        .to_string()
        .contains(start));
    assert!(s.db.redeem_pdf_grant(start, false).unwrap().is_none());
    let exchange = || {
        client
            .post(format!("{base}/api/upload/grant"))
            .header("x-colib-grant", start)
            .send()
    };
    let tokens: Value = exchange().await.unwrap().json().await.unwrap();
    assert_eq!(exchange().await.unwrap().status(), 401);
    let grants = tokens["grants"].as_array().unwrap();
    let client_upload = |idx: usize, name: &str, raw: &[u8]| {
        let token = grants[idx].as_str().unwrap();
        let mut body=format!("--files\r\nContent-Disposition: form-data; name=\"title\"\r\n\r\nExample\r\n--files\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: application/pdf\r\n\r\n").into_bytes();
        body.extend(raw);
        body.extend(b"\r\n--files--\r\n");
        client
            .post(format!("{base}/api/upload/pdf"))
            .header("x-colib-grant", token)
            .header("Content-Type", "multipart/form-data; boundary=files")
            .body(body)
            .send()
    };
    let raw = tmp.path().join("test.pdf");
    create_sample_pdf(&raw, 2, "Example");
    let bytes = fs::read(&raw).unwrap();
    assert_eq!(
        client_upload(0, "x.md", b"# should fail")
            .await
            .unwrap()
            .status(),
        400
    );
    assert_eq!(
        client_upload(0, "x.pdf", &bytes).await.unwrap().status(),
        401
    );
    assert_eq!(
        client_upload(1, "x.pdf", b"not a pdf")
            .await
            .unwrap()
            .status(),
        400
    );
    let initial = s.db.revisions().unwrap();
    assert_eq!(
        client_upload(2, "x.pdf", &bytes).await.unwrap().status(),
        201
    );
    assert!(s.db.revisions().unwrap().books > initial.books);
    assert_eq!(s.db.revisions().unwrap().graph, initial.graph);
    create_sample_pdf(&raw, 3, "Example");
    assert_eq!(
        client_upload(3, "x.pdf", &fs::read(raw).unwrap())
            .await
            .unwrap()
            .status(),
        409
    );
    assert_eq!(fs::read(cfg.pdf_dir.join("example.pdf")).unwrap(), bytes);
    s.db.rotate_token("test", "rotated").unwrap();
    assert_eq!(
        client_upload(4, "x.pdf", &bytes).await.unwrap().status(),
        401
    );
    let current = s.db.get_member("test").unwrap().unwrap();
    let batch = s.db.pdf_grants(&current, false, 120).unwrap();
    assert!(s.db.pdf_grants(&current, true, 1).is_err());
    s.db.revoke_member("test").unwrap();
    assert!(s.db.redeem_pdf_grant(&batch[0], false).unwrap().is_none());
    server.abort();
}
