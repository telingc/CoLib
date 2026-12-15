use base64::Engine;
use colib::adapters::client_pack::{
    export_client_pack, export_client_pack_with_options, LocalStdioSpec,
};
use colib::adapters::http::build_router;
use colib::adapters::mcp_stdio::process_stdio_line;
use colib::adapters::ui::render_github_pages_html;
use colib::core::auth::{authenticate_bearer, create_or_rotate_member};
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
    let (admin_rec, admin_tok) =
        create_or_rotate_member(&db, "conway", "Conway", true, None).unwrap();
    let (xavier_rec, xavier_tok) =
        create_or_rotate_member(&db, "xavier", "Xavier", false, None).unwrap();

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
fn test_sqlite_wiki_graph_index_locate_and_gaps() {
    let tmp = TempDir::new().unwrap();
    let vault_dir = tmp.path().join("vault");
    init_vault(&vault_dir).unwrap();

    // Put a decoy raw file with unique keyword to guarantee raw/ is NEVER indexed in wiki search
    fs::create_dir_all(vault_dir.join("raw").join("xavier").join("2026")).unwrap();
    fs::write(
        vault_dir.join("raw").join("xavier").join("2026").join("2026-12-15-secret.md"),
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
    assert!(en_hits[0].backlinks.contains(&"electric-potential".to_string()));

    // Short 2-char CJK query hit
    let cjk_short = db.search_wiki_terms(&["旋度".to_string()], 5).unwrap();
    assert!(!cjk_short.is_empty());
    assert_eq!(cjk_short[0].slug, "electric-potential");

    // 4-char CJK trigram hit
    let cjk_tri = db.search_wiki_terms(&["柱坐标旋度".to_string()], 5).unwrap();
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
    let (_, admin_tok) = create_or_rotate_member(&db, "conway", "Conway", true, None).unwrap();
    let (_, xavier_tok) = create_or_rotate_member(&db, "xavier", "Xavier", false, None).unwrap();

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

    // 2. MCP initialize & tools/list check (4 model + 3 app tools for member; +1 admin for admin)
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
            {"jsonrpc": "2.0", "id": 21, "method": "tools/list"}
        ]))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let xavier_tools: Vec<&str> = batch_resp[1]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert_eq!(xavier_tools.len(), 10);
    assert!(xavier_tools.contains(&"locate"));
    assert!(xavier_tools.contains(&"read"));
    assert!(xavier_tools.contains(&"commit"));
    assert!(xavier_tools.contains(&"dashboard"));
    assert!(xavier_tools.contains(&"explore"));
    assert!(xavier_tools.contains(&"app_raw_note"));
    assert!(xavier_tools.contains(&"app_focus"));
    assert!(xavier_tools.contains(&"app_pdf_page"));
    assert!(xavier_tools.contains(&"app_open_bounty"));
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
    assert_eq!(admin_tools["result"]["tools"].as_array().unwrap().len(), 11);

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
                        "tags": ["柱坐标旋度", "cylindrical curl", "1/s"],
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
    let wiki_sha1 = sc["wiki_pages"][0]["base_sha"].as_str().unwrap().to_string();
    assert!(raw_path.starts_with("raw/xavier/"));
    assert!(raw_url.starts_with("https://github.com/telingc/CoVault/blob/main/raw/xavier/"));
    assert_eq!(sc["bounty_id"], "Q-001");

    // Verify flat 5-field YAML on disk has NO title/contributors/type/summary
    let wiki_disk = fs::read_to_string(config.vault_dir.join("wiki").join("cylindrical-curl.md")).unwrap();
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
                        "tags": ["test"],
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
                        "tags": ["柱坐标旋度", "cylindrical curl", "1/s"],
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
    assert_eq!(search_res["result"]["structuredContent"]["hits"][0]["slug"], "cylindrical-curl");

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
    assert!(read_item["sources"][0]["url"].as_str().unwrap().contains("github.com/telingc/CoVault"));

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
    assert!(read_full["result"]["structuredContent"]["items"][0]["sources"][0]["markdown"]
        .as_str()
        .unwrap()
        .contains("原始手写推导过程"));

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
    assert!(dash_res["result"]["structuredContent"]["members"]
        .as_array()
        .unwrap()
        .len()
        >= 2);
    assert_eq!(
        dash_res["result"]["structuredContent"]["schema_version"],
        3
    );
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
        .contains("今日 2 人在学"));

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
    let rev_before = focus_before["result"]["structuredContent"]["rev"].as_i64().unwrap_or(0);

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
        focus_after["result"]["structuredContent"]["rev"].as_i64().unwrap_or(0),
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
    assert!(open_b_res["result"]["structuredContent"]["bounty_id"]
        .as_str()
        .unwrap()
        .starts_with("Q-"));

    assert_eq!(
        count_distinct_members(&[
            HeatmapEntry { member_id: "xavier".into(), summary: "note1".into() },
            HeatmapEntry { member_id: "xavier".into(), summary: "Q-001".into() },
            HeatmapEntry { member_id: "conway".into(), summary: "note2".into() },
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
    assert!(books_res["result"]["structuredContent"]["books"][0]["download_url"]
        .as_str()
        .unwrap()
        .contains(&format!("/api/books/{book_slug}/pdf")));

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
    assert!(cache_file.is_file(), "single-page preview should be cached on disk");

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
    assert_eq!(page_slice_cached["result"]["structuredContent"]["byte_len"], page_bytes.len());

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
    assert!(dl_ps1.contains("/api/books/$BookSlug/pdf"));
    assert!(skill_dir.join("scripts").join("download.sh").is_file());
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
        vault_dir.join("raw").join("conway").join("2026").join("2026-12-14-electric-potential.md"),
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
    assert_eq!(report.migrated_pages, vec!["wiki/electric-potential.md".to_string()]);
    assert_eq!(report.removed_legacy_files, 1);
    assert_eq!(report.removed_source_wrappers, 1);
    assert!(!vault_dir.join("wiki").join("concepts").exists());
    assert!(!vault_dir.join("wiki").join("sources").exists());

    let migrated = fs::read_to_string(vault_dir.join("wiki").join("electric-potential.md")).unwrap();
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
    assert!(default_inst.contains("双层引证"));
    assert!(default_inst.contains("中文"));
    assert!(embedded.skill_constitution().contains("中文"));
    assert!(embedded.skill_init_workflow().contains("pin_to_panel=false"));
    assert!(embedded.skill_init_workflow().contains("topology"));
    assert!(embedded.skill_upload_transform().contains("严禁"));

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
    let (member, _) = create_or_rotate_member(&db, "conway", "Conway", true, None).unwrap();
    let config = Arc::new(cfg);
    let prompts = Arc::new(PromptStore::new(Some(config.prompts_dir.clone())));
    let service = CoreService::new(config, db, prompts);

    let loc = service.locate_wiki(None, 8).unwrap();
    assert_eq!(loc.mode, "directory");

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

    let list_reply = process_stdio_line(
        &service,
        &member,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
    )
    .await
    .unwrap();
    let tools = list_reply["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 11);

    let dash_reply = process_stdio_line(
        &service,
        &member,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"dashboard","arguments":{"view":"overview"}}}"#,
    )
    .await
    .unwrap();
    assert_eq!(dash_reply["result"]["structuredContent"]["mode"], "overview");

    let bad_reply = process_stdio_line(&service, &member, "{not json").await.unwrap();
    assert_eq!(bad_reply["error"]["code"], -32700);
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
    assert_eq!(manifest["version"], "0.3.1");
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
        binary_path: PathBuf::from(r"e:\myspace\apps\colib\target\release\colib.exe"),
        data_dir: PathBuf::from(r"e:\myspace\apps\colib\data"),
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
        r"e:\myspace\apps\colib\target\release\colib.exe"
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
    assert!(clone_a.join("concurrent.md").is_file());
    assert!(clone_a.join("local.md").is_file());
}
