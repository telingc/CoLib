use crate::adapters::mcp::{handle_rpc_value, RpcDispatchOutcome};
use crate::core::db::MemberRecord;
use crate::core::service::CoreService;
use anyhow::Result;
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use tokio::sync::mpsc;

/// Run local MCP transport over NDJSON stdin/stdout.
/// All logs/diagnostics MUST go to stderr; stdout is strictly reserved for JSON-RPC frames.
pub async fn run_stdio(service: CoreService, member: MemberRecord) -> Result<()> {
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();

    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        let locked = stdin.lock();
        for line_res in locked.lines() {
            match line_res {
                Ok(line) => {
                    if tx.send(line).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });

    while let Some(raw_line) = rx.recv().await {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // A long-lived stdio session must not survive a credential change.
        if !service.db.get_member(&member.id)?.is_some_and(|m| {
            !m.revoked && m.token_hash == member.token_hash && m.role == member.role
        }) {
            anyhow::bail!("成员凭据已失效，请重新连接");
        }
        service.db.record_connection(&member, None)?;
        if let Some(reply) = process_stdio_line(&service, &member, trimmed).await {
            let serialized = serde_json::to_string(&reply)?;
            let stdout = std::io::stdout();
            let mut out = stdout.lock();
            out.write_all(serialized.as_bytes())?;
            out.write_all(b"\n")?;
            out.flush()?;
        }
    }

    Ok(())
}

/// Process a single NDJSON line for Stdio MCP transport. Returns `None` for notifications.
pub async fn process_stdio_line(
    service: &CoreService,
    member: &MemberRecord,
    line: &str,
) -> Option<Value> {
    let val: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => {
            return Some(json!({
                "jsonrpc": "2.0",
                "error": { "code": -32700, "message": format!("Parse error: {e}") },
                "id": null
            }));
        }
    };

    match handle_rpc_value(service, member, val).await {
        RpcDispatchOutcome::BadRequest(err_val) | RpcDispatchOutcome::Response(err_val) => {
            Some(err_val)
        }
        RpcDispatchOutcome::NotificationAccepted => None,
    }
}
