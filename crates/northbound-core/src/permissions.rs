//! MCP permissions model. The MCP server enforces these on EVERY tool call;
//! they are edited ONLY in the desktop app (Settings → MCP Permissions) or
//! by hand in the Settings document — deliberately NOT through MCP itself,
//! so an agent can never grant itself permissions.
//!
//! Model:
//! - **Kill switch**: `server_enabled` (default true). When false, every
//!   tool call is refused.
//! - **Categories**: each tool is Read, Write, or Destructive (send/delete
//!   class). Safe defaults: Read = allow, Write = allow, Destructive = DENY
//!   until the user enables it.
//! - **Per-tool overrides**: `tool.<name>: allow|deny` beats the category.
//! - **Per-client overrides**: `client.<client name>.<tool or category>:
//!   allow|deny` beats the global tool/category setting. Client identity is
//!   the MCP `clientInfo.name` from `initialize`.
//!
//! The effective map lives in the store settings table (key
//! `mcp_permissions`, JSON object of line → value, same shape as the
//! Settings document's MCP Permissions section).

use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolClass {
    Read,
    Write,
    Destructive,
}

/// Classify a tool by name. Unknown tools are treated as Write (never
/// silently Read, never auto-Destructive).
pub fn classify(tool: &str) -> ToolClass {
    match tool {
        // destructive / send class — off by default
        "send_message" | "delete_event" | "delete_contact" | "discard_draft"
        | "merge_contacts" | "delete_folder" => ToolClass::Destructive,
        // read class
        t if t.starts_with("list_")
            || t.starts_with("get_")
            || t.starts_with("search_")
            || t == "read_message"
            || t == "is_vip" => ToolClass::Read,
        // everything else mutates state but is recoverable
        _ => ToolClass::Write,
    }
}

pub fn class_name(c: ToolClass) -> &'static str {
    match c {
        ToolClass::Read => "read",
        ToolClass::Write => "write",
        ToolClass::Destructive => "destructive",
    }
}

pub type PermissionMap = BTreeMap<String, String>;

fn val(map: &PermissionMap, key: &str) -> Option<bool> {
    map.get(key).map(|v| v.eq_ignore_ascii_case("allow") || v.eq_ignore_ascii_case("true"))
}

/// Decide whether `client` may call `tool` under `map`.
/// Resolution order: kill switch → per-client tool → per-client category →
/// per-tool → per-category → safe default (Read/Write allow, Destructive deny).
pub fn allowed(map: &PermissionMap, client: &str, tool: &str) -> bool {
    if let Some(on) = val(map, "server_enabled") {
        if !on {
            return false;
        }
    }
    let class = classify(tool);
    let cname = class_name(class);
    if !client.is_empty() {
        if let Some(v) = val(map, &format!("client.{client}.{tool}")) {
            return v;
        }
        if let Some(v) = val(map, &format!("client.{client}.{cname}")) {
            return v;
        }
    }
    if let Some(v) = val(map, &format!("tool.{tool}")) {
        return v;
    }
    if let Some(v) = val(map, &format!("category.{cname}")) {
        return v;
    }
    !matches!(class, ToolClass::Destructive)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_safe() {
        let m = PermissionMap::new();
        assert!(allowed(&m, "Claude Desktop", "list_messages"));
        assert!(allowed(&m, "Claude Desktop", "create_draft"));
        assert!(!allowed(&m, "Claude Desktop", "send_message"));
        assert!(!allowed(&m, "Claude Desktop", "delete_event"));
    }

    #[test]
    fn overrides_and_kill_switch() {
        let mut m = PermissionMap::new();
        m.insert("tool.send_message".into(), "allow".into());
        assert!(allowed(&m, "any", "send_message"));
        m.insert("client.Evil Bot.send_message".into(), "deny".into());
        assert!(!allowed(&m, "Evil Bot", "send_message"));
        m.insert("server_enabled".into(), "false".into());
        assert!(!allowed(&m, "any", "list_messages"));
    }
}
