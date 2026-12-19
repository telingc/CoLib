use colib::adapters::mcp_stdio::process_stdio_line;
use colib::core::{db::MemberRecord, service::CoreService};
use serde_json::{json, Value};

// Exercise the same proposal, editor ticket and explicit review boundary as
// an actual multipart upload. Only disposable service instances use this.
pub async fn finish_upload(
    s: &CoreService,
    user: &MemberRecord,
    meta: &Value,
    slug: &str,
) -> Value {
    async fn tool(s: &CoreService, user: &MemberRecord, name: &str, args: Value) -> Value {
        let req = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":args}});
        let res = process_stdio_line(s, user, &req.to_string()).await.unwrap();
        let out = &res["result"];
        assert_ne!(out["isError"], true, "{out}");
        out[if name == "app_notes" {
            "_meta"
        } else {
            "structuredContent"
        }]
        .clone()
    }
    assert_eq!(meta["status"], "pending");
    assert!(meta.get("raw_path").is_none());
    assert!(meta["next"].as_str().unwrap().contains("Wiki"));
    let id = &meta["draft_id"];
    let first = tool(s, user, "app_notes", json!({"action":"get","draft_id":id})).await;
    assert_eq!(first["impact"]["pages"], json!([]));
    let feedback = tool(
        s,
        user,
        "app_notes",
        json!({"action":"request_edit","draft_id":id,
        "guard":first["guard"],"feedback":"整理中文 Wiki"}),
    )
    .await;
    let proposal = tool(
        s,
        user,
        "notes",
        json!({"action":"prepare","draft_id":id,
        "edit_ticket":feedback["ticket"],"request":{"wiki_updates":[{
            "slug":slug,"tags":["推导","原理","笔记","例题"],
            "markdown_body":"# 推导\n\n保留这次讨论 {{colib:raw-citation}}"
        }]}}),
    )
    .await;
    let updated = &proposal["draft_id"];
    let view = tool(
        s,
        user,
        "app_notes",
        json!({"action":"get","draft_id":updated}),
    )
    .await;
    assert_eq!(view["request"]["raw"], first["request"]["raw"]);
    assert_eq!(view["impact"]["note_date"], meta["note_date"]);
    let result = tool(
        s,
        user,
        "app_notes",
        json!({"action":"confirm","draft_id":updated,"guard":view["guard"]}),
    )
    .await;
    assert_eq!(result["status"], "confirmed");
    assert_eq!(result["raw_path"], view["impact"]["raw_path"]);
    assert!(s.config.vault_dir.join(format!("wiki/{slug}.md")).is_file());
    view
}
