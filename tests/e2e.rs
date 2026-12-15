use base64::Engine;
use colib::adapters::client_pack::{
    export_client_pack, export_client_pack_with_options, LocalStdioSpec,
};
use colib::adapters::http::build_router;
use colib::adapters::mcp_stdio::process_stdio_line;
use colib::adapters::ui::render_github_pages_html;
use colib::core::auth::{authenticate_bearer, create_or_rotate_member};
use colib::core::config::AppConfig;
use colib::core::db::{ChunkInput, Db, DocumentRecord};
use colib::core::gemini::{AiBackend, MockAiClient};
use colib::core::git;
use colib::core::librarian::spawn_librarian_worker;
use colib::core::pdf::{inspect_pdf, slice_pdf_pages};
use colib::core::search::{find_study_peers, search_library};
use colib::core::service::CoreService;
use colib::core::vault::{count_distinct_members, init_vault, rebuild_derived_files, HeatmapEntry};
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
                Operation::new("Tj", vec![Object::string_literal(format!("Page {i} of {title}"))]),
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
    let (admin_rec, admin_tok) = create_or_rotate_member(&db, "telingc", "telingc", true, None).unwrap();
    let (alice_rec, alice_tok) = create_or_rotate_member(&db, "alice", "Alice", false, None).unwrap();

    assert_eq!(admin_rec.role, "admin");
    assert_eq!(alice_rec.role, "member");
    assert_ne!(admin_rec.token_hash, admin_tok);

    let auth_admin = authenticate_bearer(&db, Some(&format!("Bearer {admin_tok}"))).unwrap();
    assert_eq!(auth_admin.unwrap().id, "telingc");

    let auth_wrong = authenticate_bearer(&db, Some("Bearer clb_alice_wrong")).unwrap();
    assert!(auth_wrong.is_none());

    assert!(db.revoke_member("alice").unwrap());
    let auth_revoked = authenticate_bearer(&db, Some(&format!("Bearer {alice_tok}"))).unwrap();
    assert!(auth_revoked.is_none());
}

#[tokio::test]
async fn test_sqlite_fts5_english_cjk_and_vector_hybrid_search() {
    let tmp = TempDir::new().unwrap();
    let vault_dir = tmp.path().join("vault");
    init_vault(&vault_dir).unwrap();
    let db = Db::open_in_memory().unwrap();
    let ai = MockAiClient::new(768);

    let text1 = "静电场与电势梯度 Gauss Law: E = -grad V and divergence of E equals rho/eps0.";
    let emb1 = ai.embed(text1, "RETRIEVAL_DOCUMENT").await.unwrap();
    db.replace_document_with_chunks(
        &DocumentRecord {
            path: "wiki/concepts/gauss-law.md".to_string(),
            doc_type: "concept".to_string(),
            title: "Gauss' Law".to_string(),
            summary: "高斯定理与电势梯度".to_string(),
            contributors_json: "[\"telingc\"]".to_string(),
            tags_json: "[\"electrostatics\"]".to_string(),
            updated_at: "2026-12-14".to_string(),
            content_hash: "h1".to_string(),
        },
        &[ChunkInput {
            heading: "Integral & Differential".to_string(),
            page_anchor: Some(72),
            content: text1.to_string(),
            embedding: Some(emb1),
        }],
    )
    .unwrap();

    let text2 = "柱坐标旋度推导与 1/s 几何微元直观理解";
    let emb2 = ai.embed(text2, "RETRIEVAL_DOCUMENT").await.unwrap();
    db.replace_document_with_chunks(
        &DocumentRecord {
            path: "wiki/concepts/curl.md".to_string(),
            doc_type: "concept".to_string(),
            title: "Curl of Fields".to_string(),
            summary: "旋度推导".to_string(),
            contributors_json: "[\"lin\"]".to_string(),
            tags_json: "[\"vector\"]".to_string(),
            updated_at: "2026-12-14".to_string(),
            content_hash: "h2".to_string(),
        },
        &[ChunkInput {
            heading: "Cylindrical".to_string(),
            page_anchor: Some(41),
            content: text2.to_string(),
            embedding: Some(emb2),
        }],
    )
    .unwrap();

    // 4-char CJK trigram hit
    let hits_cjk = search_library(&vault_dir, &db, &ai, "电势梯度", "keyword", "wiki", 5)
        .await
        .unwrap();
    assert!(!hits_cjk.is_empty());
    assert_eq!(hits_cjk[0].path, "wiki/concepts/gauss-law.md");

    // 2-char CJK fallback LIKE hit
    let hits_short = search_library(&vault_dir, &db, &ai, "旋度", "keyword", "wiki", 5)
        .await
        .unwrap();
    assert!(!hits_short.is_empty());
    assert_eq!(hits_short[0].path, "wiki/concepts/curl.md");

    // Hybrid English + semantic query
    let hits_hybrid = search_library(&vault_dir, &db, &ai, "Gauss divergence", "hybrid", "all", 5)
        .await
        .unwrap();
    assert!(!hits_hybrid.is_empty());
    assert_eq!(hits_hybrid[0].path, "wiki/concepts/gauss-law.md");
}

#[test]
fn test_lopdf_inspect_and_slice_pages() {
    let tmp = TempDir::new().unwrap();
    let pdf_path = tmp.path().join("sample.pdf");
    create_sample_pdf(&pdf_path, 5, "Sample Physics Notes");

    let info = inspect_pdf(&pdf_path, "fallback").unwrap();
    assert_eq!(info.page_count, 5);
    assert_eq!(info.title, "Sample Physics Notes");
    assert!(!info.chapters.is_empty());

    let sliced_bytes = slice_pdf_pages(&pdf_path, 2, 3).unwrap();
    let sliced_doc = Document::load_mem(&sliced_bytes).unwrap();
    assert_eq!(sliced_doc.get_pages().len(), 2);
}

#[tokio::test]
async fn test_full_e2e_mcp_upload_git_pdf_revert_lint_and_pages() {
    let tmp = TempDir::new().unwrap();
    let data_dir = tmp.path().join("data");
    let cfg = AppConfig::for_test(data_dir.clone());

    init_vault(&cfg.vault_dir).unwrap();
    git::ensure_repo(&cfg.vault_dir, &cfg.git_branch, None).unwrap();
    let _ = git::commit_all(&cfg.vault_dir, "chore: init vault").unwrap();

    let db = Db::open(&cfg.db_path).unwrap();
    let (_, admin_tok) = create_or_rotate_member(&db, "telingc", "telingc", true, None).unwrap();
    let (_, lin_tok) = create_or_rotate_member(&db, "lin", "林致远", false, None).unwrap();

    let ai: Arc<dyn AiBackend> = Arc::new(MockAiClient::new(cfg.embed_dim));
    let config = Arc::new(cfg);
    let librarian = spawn_librarian_worker(config.clone(), db.clone(), ai.clone());
    let prompts = Arc::new(PromptStore::new(Some(config.prompts_dir.clone())));
    let service = CoreService::new(config.clone(), db.clone(), ai.clone(), librarian, prompts);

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

    // 2. MCP initialize (negotiates protocolVersion & Mcp-Session-Id) + Streamable HTTP GET/DELETE/batch
    let init_raw = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&lin_tok)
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

    let get_mcp = client.get(format!("{base}/mcp")).send().await.unwrap();
    assert_eq!(get_mcp.status(), 405);
    let del_mcp = client
        .delete(format!("{base}/mcp"))
        .bearer_auth(&lin_tok)
        .send()
        .await
        .unwrap();
    assert_eq!(del_mcp.status(), 204);

    // JSON-RPC batch request
    let batch_resp: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&lin_tok)
        .json(&json!([
            {"jsonrpc": "2.0", "id": 20, "method": "ping"},
            {"jsonrpc": "2.0", "id": 21, "method": "tools/list"}
        ]))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(batch_resp.as_array().unwrap().len(), 2);
    let lin_tool_names: Vec<&str> = batch_resp[1]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert_eq!(lin_tool_names.len(), 7);
    assert!(!lin_tool_names.contains(&"init"));
    assert!(lin_tool_names.contains(&"browse"));
    assert!(lin_tool_names.contains(&"dashboard"));
    assert!(lin_tool_names.contains(&"app_pdf_page"));
    assert!(lin_tool_names.contains(&"submit"));
    assert!(!lin_tool_names.contains(&"admin"));
    let app_pdf_tool = batch_resp[1]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "app_pdf_page")
        .unwrap();
    assert_eq!(app_pdf_tool["_meta"]["ui"]["visibility"], json!(["app"]));
    let dash_tool = batch_resp[1]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "dashboard")
        .unwrap();
    let entrypoints = dash_tool["_meta"]["com.google.antigravity/ui"]["entrypoints"]
        .as_array()
        .unwrap();
    assert_eq!(entrypoints.len(), 2);
    assert_eq!(entrypoints[0]["type"], "aux_pane");
    assert_eq!(entrypoints[1]["type"], "global");

    // Verify read(path="SCHEMA.md") can be used by Skill init workflow
    let schema_read: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&lin_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 22,
            "method": "tools/call",
            "params": { "name": "read", "arguments": { "path": "SCHEMA.md" } }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(schema_read["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("SCHEMA.md"));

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
    let admin_tool_names: Vec<&str> = admin_tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert_eq!(admin_tool_names.len(), 8);
    assert!(admin_tool_names.contains(&"admin"));
    assert!(admin_tool_names.contains(&"dashboard"));

    // 3. Submit Markdown as @lin (question -> opens bounty)
    let submit_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&lin_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "submit",
                "arguments": {
                    "action": "markdown",
                    "title": "柱坐标旋度推导疑问",
                    "kind": "question",
                    "library_citation": "《Griffiths 4e》§1.4.2, p.41",
                    "content": "为什么柱坐标下旋度 z 分量需要 1/s 因子？"
                }
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let job1 = submit_res["result"]["structuredContent"]["job_id"]
        .as_str()
        .unwrap()
        .to_string();
    let raw_path = submit_res["result"]["structuredContent"]["raw_path"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(raw_path.starts_with("raw/lin/"));

    // Poll via pulse(job_id) until Librarian finishes
    let mut job1_commit = None;
    for _ in 0..40 {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let chk: Value = client
            .post(format!("{base}/mcp"))
            .bearer_auth(&lin_tok)
            .json(&json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": { "name": "pulse", "arguments": { "job_id": job1 } }
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let status_str = chk["result"]["structuredContent"]["job"]["status"]
            .as_str()
            .unwrap();
        if status_str == "done" {
            job1_commit = chk["result"]["structuredContent"]["job"]["commit_hash"]
                .as_str()
                .map(str::to_string);
            break;
        }
        assert_ne!(status_str, "failed");
    }
    let commit1 = job1_commit.expect("job1 should finish and produce commit hash");

    // Verify bare remote received commit & OPEN_QUESTIONS has Q-001
    let oq_text = fs::read_to_string(config.vault_dir.join("wiki").join("OPEN_QUESTIONS.md")).unwrap();
    assert!(oq_text.contains("Q-001"));
    assert!(oq_text.contains("@lin"));

    let index_text = fs::read_to_string(config.vault_dir.join("INDEX.md")).unwrap();
    assert!(index_text.contains("柱坐标旋度推导疑问"));

    // Verify distinct member counting helper
    assert_eq!(
        count_distinct_members(&[
            HeatmapEntry { member_id: "lin".into(), summary: "note1".into() },
            HeatmapEntry { member_id: "lin".into(), summary: "Q-001".into() },
            HeatmapEntry { member_id: "telingc".into(), summary: "note2".into() },
        ]),
        2
    );

    // 4. Verify browse, search, read, pulse, dashboard & ui:// resource
    let browse_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 60,
            "method": "tools/call",
            "params": { "name": "browse", "arguments": { "view": "bounties" } }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(browse_res["result"]["structuredContent"]["bounties"][0]["id"], "Q-001");

    let search_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": { "name": "search", "arguments": { "query": "柱坐标旋度", "mode": "hybrid" } }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(!search_res["result"]["structuredContent"]["hits"]
        .as_array()
        .unwrap()
        .is_empty());

    let read_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 61,
            "method": "tools/call",
            "params": { "name": "read", "arguments": { "path": &raw_path } }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(read_res["result"]["content"][0]["text"].as_str().unwrap().contains("1/s"));

    let peers = find_study_peers(&config.vault_dir, &db, Some("柱坐标"), 14).unwrap();
    assert!(!peers.is_empty());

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
    assert!(dash_res["result"]["structuredContent"]["members"]
        .as_array()
        .unwrap()
        .len()
        >= 2);
    // Distinct member count for @lin (has both raw note and Q-001) should report 1, not 2
    assert!(dash_res["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("今日 1 人在学"));
    assert!(!dash_res["result"]["structuredContent"]["graph"]["nodes"]
        .as_array()
        .unwrap()
        .is_empty());

    // Verify dashboard(view="note") returns polished Wiki + linked original raw submission
    let inspect_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 71,
            "method": "tools/call",
            "params": { "name": "dashboard", "arguments": { "view": "note", "path": &raw_path } }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(inspect_res["result"]["structuredContent"]["mode"], "note");
    assert!(inspect_res["result"]["structuredContent"]["polished"]["path"]
        .as_str()
        .unwrap()
        .starts_with("wiki/concepts/"));
    assert_eq!(
        inspect_res["result"]["structuredContent"]["raw_notes"][0]["path"]
            .as_str()
            .unwrap(),
        raw_path
    );

    let ui_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "resources/read",
            "params": { "uri": "ui://colib/panel.html" }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let ui_html = ui_res["result"]["contents"][0]["text"].as_str().unwrap();
    assert!(ui_html.contains("CoLib") && ui_html.contains("ui/initialize"));

    // 5. Upload a long 35-page PDF (>30 pages) -> cataloged immediately, then ingest_chapter Ch.1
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
    assert_eq!(upload_json["mode"], "long_pdf_on_demand");
    let book_slug = upload_json["book_slug"].as_str().unwrap().to_string();

    // Verify dashboard(view="pdf") and app_pdf_page single-page slice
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
    assert_eq!(pdf_view_res["result"]["structuredContent"]["total_pages"], 35);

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
    let sliced_doc = Document::load_mem(&page_bytes).unwrap();
    assert_eq!(sliced_doc.get_pages().len(), 1);

    let ch_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "tools/call",
            "params": {
                "name": "submit",
                "arguments": { "action": "ingest_chapter", "book_slug": book_slug, "chapter_num": 1 }
            }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let ch_job = ch_res["result"]["structuredContent"]["job_id"]
        .as_str()
        .unwrap()
        .to_string();

    let mut ch_done = false;
    for _ in 0..40 {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let chk: Value = client
            .post(format!("{base}/mcp"))
            .bearer_auth(&admin_tok)
            .json(&json!({
                "jsonrpc": "2.0",
                "id": 10,
                "method": "tools/call",
                "params": { "name": "pulse", "arguments": { "job_id": ch_job } }
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let st = chk["result"]["structuredContent"]["job"]["status"]
            .as_str()
            .unwrap();
        if st == "done" {
            ch_done = true;
            break;
        }
        assert_ne!(st, "failed");
    }
    assert!(ch_done, "chapter ingestion should complete");

    // 6. Admin revert on commit1 (raw file must stay intact!)
    let rev_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/call",
            "params": { "name": "admin", "arguments": { "action": "revert", "target": commit1 } }
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(rev_res["result"]["isError"].is_null());
    assert!(config.vault_dir.join(&raw_path).exists(), "raw submission must remain intact after revert");

    // 7. Admin lint
    let lint_res: Value = client
        .post(format!("{base}/mcp"))
        .bearer_auth(&admin_tok)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "tools/call",
            "params": { "name": "admin", "arguments": { "action": "lint", "full_semantic": true } }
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

    // 8. Build sanitized shadcn/ui GitHub Pages HTML & export client onboarding pack
    let dash = rebuild_derived_files(&config.vault_dir, &db).unwrap();
    let pages_html = render_github_pages_html(&serde_json::to_string(&dash).unwrap());
    assert!(pages_html.contains("colib-data") && pages_html.contains(&dash.today));

    let pack_dir = tmp.path().join("client_pack");
    export_client_pack(&pack_dir, &base, "lin", &lin_tok).unwrap();
    assert!(pack_dir.join("antigravity-mcp_config.json").is_file());
    assert!(pack_dir.join("codex-config.toml").is_file());
    assert!(pack_dir.join("credentials.json").is_file());
    let skill_dir = pack_dir.join("skills").join("colib-librarian");
    let skill_md_text = fs::read_to_string(skill_dir.join("SKILL.md")).unwrap();
    assert!(!skill_md_text.contains(&lin_tok), "SKILL.md must never contain plaintext token");
    assert!(skill_dir.join("references").join("init-workflow.md").is_file());
    assert!(skill_dir.join("references").join("upload-transform.md").is_file());
    assert!(skill_dir.join("references").join("query-and-cite.md").is_file());
    assert!(skill_dir.join("scripts").join("upload.ps1").is_file());
    assert!(skill_dir.join("scripts").join("upload.sh").is_file());
    let codex_cfg = fs::read_to_string(pack_dir.join("codex-config.toml")).unwrap();
    assert!(codex_cfg.contains("startup_timeout_sec = 5"));
    assert!(codex_cfg.contains("[mcp_servers.colib.http_headers]"));
    assert!(pack_dir.join("Drop to CoLib.cmd").is_file());
    assert!(pack_dir.join("plugins").join("colib").join("plugin.json").is_file());
}

#[test]
fn test_prompt_store_embedded_and_hot_override() {
    let embedded = PromptStore::embedded();
    let default_inst = embedded.mcp_instructions();
    assert!(default_inst.contains("browse"));
    assert!(default_inst.contains("双层引证"));

    let compiled = embedded.render_compile(&[
        ("schema_md", "S"),
        ("index_md", "I"),
        ("open_questions_md", "Q"),
        ("related_ctx", "R"),
        ("member_id", "lin"),
        ("source_kind", "note"),
        ("source_rel_path", "raw/lin/a.md"),
        ("source_title", "Gauss"),
        ("library_citation", "Griffiths"),
        ("source_text", "Body"),
    ]);
    assert!(compiled.contains("@lin") && compiled.contains("Griffiths"));

    let tmp = TempDir::new().unwrap();
    fs::write(
        tmp.path().join("mcp_instructions.md"),
        "Custom runtime prompt override",
    )
    .unwrap();
    let overridden = PromptStore::new(Some(tmp.path().to_path_buf()));
    assert_eq!(overridden.mcp_instructions(), "Custom runtime prompt override");
    assert!(overridden.skill_init_workflow().contains("init"));
}

#[tokio::test]
async fn test_core_service_and_mcp_stdio_roundtrip() {
    let tmp = TempDir::new().unwrap();
    let cfg = AppConfig::for_test(tmp.path().join("data"));
    init_vault(&cfg.vault_dir).unwrap();
    let db = Db::open(&cfg.db_path).unwrap();
    let (member, _) = create_or_rotate_member(&db, "telingc", "telingc", true, None).unwrap();
    let ai: Arc<dyn AiBackend> = Arc::new(MockAiClient::new(cfg.embed_dim));
    let config = Arc::new(cfg);
    let librarian = spawn_librarian_worker(config.clone(), db.clone(), ai.clone());
    let prompts = Arc::new(PromptStore::new(Some(config.prompts_dir.clone())));
    let service = CoreService::new(config, db, ai, librarian, prompts);

    // CoreService direct browse works without HTTP/MCP
    let overview = service.browse_overview().unwrap();
    assert!(overview.contains("CoLib"));

    // Notification produces no stdout frame
    let notif = process_stdio_line(
        &service,
        &member,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
    )
    .await;
    assert!(notif.is_none());

    // initialize returns custom instructions & protocol version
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

    // tools/list returns admin + dashboard with aux_pane + global entrypoints
    let list_reply = process_stdio_line(
        &service,
        &member,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
    )
    .await
    .unwrap();
    let tools = list_reply["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 8);

    // tools/call dashboard(view="overview")
    let dash_reply = process_stdio_line(
        &service,
        &member,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"dashboard","arguments":{"view":"overview"}}}"#,
    )
    .await
    .unwrap();
    assert_eq!(dash_reply["result"]["structuredContent"]["mode"], "overview");

    // Malformed JSON yields -32700 parse error
    let bad_reply = process_stdio_line(&service, &member, "{not json").await.unwrap();
    assert_eq!(bad_reply["error"]["code"], -32700);
}

#[test]
fn test_export_antigravity_plugin_bundle() {
    let tmp = TempDir::new().unwrap();
    let prompts = PromptStore::embedded();

    // 1. Remote HTTP plugin bundle
    let remote_out = tmp.path().join("remote");
    export_client_pack_with_options(
        &remote_out,
        "https://colib.example.com",
        "lin",
        "clb_lin_secret",
        &prompts,
        None,
    )
    .unwrap();
    let plugin_dir = remote_out.join("plugins").join("colib");
    let manifest: Value =
        serde_json::from_str(&fs::read_to_string(plugin_dir.join("plugin.json")).unwrap()).unwrap();
    let keys: Vec<&str> = manifest
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    for k in &keys {
        assert!(
            matches!(
                *k,
                "name" | "displayName" | "version" | "description" | "logo" | "suggestedPrompts"
            ),
            "unexpected top-level key in plugin.json: {k}"
        );
    }
    assert_eq!(manifest["name"], "colib");
    assert_eq!(manifest["logo"], "assets/logo.svg");
    assert!(plugin_dir.join("assets").join("logo.svg").is_file());
    let mcp_cfg: Value =
        serde_json::from_str(&fs::read_to_string(plugin_dir.join("mcp_config.json")).unwrap())
            .unwrap();
    assert_eq!(
        mcp_cfg["mcpServers"]["colib"]["url"],
        "https://colib.example.com/mcp"
    );
    let skill_md = fs::read_to_string(
        plugin_dir
            .join("skills")
            .join("colib-librarian")
            .join("SKILL.md"),
    )
    .unwrap();
    assert!(!skill_md.contains("clb_lin_secret"));

    // 2. Local Stdio plugin bundle
    let local_out = tmp.path().join("local");
    let spec = LocalStdioSpec {
        binary_path: PathBuf::from(r"e:\myspace\apps\colib\target\release\colib.exe"),
        data_dir: PathBuf::from(r"e:\myspace\apps\colib\data"),
        mock_ai: true,
        http_port: Some(3456),
    };
    export_client_pack_with_options(
        &local_out,
        "http://127.0.0.1:3456",
        "telingc",
        "clb_telingc_secret",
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
        r"e:\myspace\apps\colib\target\release\colib.exe"
    );
    assert!(local_plugin.join("mcp_config.remote.json").is_file());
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
fn test_gemini_compile_schema_and_json_parsing() {
    let schema = colib::core::gemini::compile_plan_response_schema();
    assert_eq!(schema["type"], "OBJECT");
    assert!(schema["properties"]["concept_updates"]["items"]["properties"]["markdown_body"].is_object());

    let raw = r##"```json
{
  "source_summary": "测试总结",
  "source_tags": ["electrostatics"],
  "concept_updates": [
    {
      "path": "wiki/concepts/test-concept.md",
      "title": "Test Concept",
      "summary": "简明定义",
      "tags": ["note"],
      "markdown_body": "# Test Concept\n\n## 馆藏权威出处\n- [《Griffiths 4e》]\n\n## 小组共学理解\n- [@conway, 2026-12-15]"
    }
  ],
  "new_bounty_title": null,
  "new_bounty_citation": null,
  "resolves_bounty_id": null,
  "log_summary": "整合测试笔记"
}
```"##;
    let plan = colib::core::gemini::parse_compile_plan_json(raw).unwrap();
    assert_eq!(plan.source_summary, "测试总结");
    assert_eq!(plan.concept_updates.len(), 1);
    assert_eq!(plan.concept_updates[0].path, "wiki/concepts/test-concept.md");
    assert_eq!(plan.log_summary, "整合测试笔记");
}

#[test]
fn test_db_recover_stale_processing_jobs() {
    let db = Db::open_in_memory().unwrap();
    db.enqueue_job("job-1", "ingest_md", "conway", "{}").unwrap();
    let claimed = db.claim_next_job().unwrap().unwrap();
    assert_eq!(claimed.status, "processing");
    assert!(db.claim_next_job().unwrap().is_none());

    let recovered = db.recover_stale_processing_jobs().unwrap();
    assert_eq!(recovered, 1);

    let reclaimed = db.claim_next_job().unwrap().unwrap();
    assert_eq!(reclaimed.id, "job-1");
    assert_eq!(reclaimed.status, "processing");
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

    // Seed initial commit from clone A to bare remote
    init_vault(&clone_a).unwrap();
    let h0 = git::commit_and_push(&clone_a, "main", Some(&remote_url), true, "init vault")
        .unwrap()
        .unwrap();
    assert!(!h0.is_empty());

    // Clone B pulls and pushes a concurrent commit directly to bare remote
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

    // Clone A makes a local change and calls commit_and_push: should rebase over peer commit and push cleanly
    fs::write(clone_a.join("local.md"), "from librarian").unwrap();
    let post_rebase_hash =
        git::commit_and_push(&clone_a, "main", Some(&remote_url), true, "librarian commit")
            .unwrap()
            .unwrap();
    assert!(!post_rebase_hash.is_empty());
    assert!(clone_a.join("concurrent.md").is_file());
    assert!(clone_a.join("local.md").is_file());
}
