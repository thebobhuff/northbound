//! Northbound MCP server — implements the Model Context Protocol,
//! **spec revision 2025-11-25** (the current protocol version per
//! modelcontextprotocol.io, verified 2026-12-10), JSON-RPC 2.0.
//!
//! Transports: stdio (default) and Streamable HTTP (`--http <port>`, POST /mcp).
//! Version negotiation: initialize accepts 2025-11-25 / 2025-06-18 /
//! 2025-03-26 / 2024-11-05 and answers with the client's version when
//! supported, else 2025-11-25. Stateless per-request `_meta`
//! (`io.modelcontextprotocol/protocolVersion`) is also honored, so clients
//! that skip initialize still work. Works with ANY MCP host — Claude Desktop,
//! Muse, MCP Inspector, or any other agent — not just Claude.
//!
//! Tools operate on the same SQLite store as the desktop app.
//! Store path: $NORTHBOUND_DB, else the per-OS app data dir. An empty store is
//! seeded with the demo mailbox so the server is testable with no accounts.

use anyhow::Result;
use chrono::{DateTime, Utc};
use northbound_core::focus::{Bucket, FocusRules};
use northbound_core::model::*;
use northbound_core::Store;
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub const LATEST_VERSION: &str = "2025-11-25";
pub const SUPPORTED_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

fn db_path() -> PathBuf {
    if let Ok(p) = std::env::var("NORTHBOUND_DB") {
        return PathBuf::from(p);
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    #[cfg(target_os = "macos")]
    let base = format!("{home}/Library/Application Support/Northbound");
    #[cfg(not(target_os = "macos"))]
    let base = format!("{home}/.local/share/northbound");
    let dir = PathBuf::from(base);
    std::fs::create_dir_all(&dir).ok();
    dir.join("northbound.db")
}

struct Server {
    store: Arc<Store>,
    /// clientInfo.name from initialize (used as drafts' created_by).
    client_name: Mutex<String>,
}

fn s(args: &Value, k: &str) -> String {
    args.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string()
}
fn str_list(args: &Value, k: &str) -> Vec<String> {
    args.get(k)
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str().map(|y| y.to_string())).collect())
        .unwrap_or_default()
}
fn parse_dt(v: Option<&str>, fallback: DateTime<Utc>) -> DateTime<Utc> {
    v.and_then(|x| DateTime::parse_from_rfc3339(x).ok())
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or(fallback)
}

fn msg_summary(m: &Message) -> Value {
    json!({
        "id": m.id, "account_id": m.account_id, "folder": m.folder,
        "from": m.sender, "to": m.recipients, "subject": m.subject,
        "date": m.date.to_rfc3339(), "is_read": m.is_read,
        "is_flagged": m.is_flagged, "has_attachments": m.has_attachments,
        "has_html": m.body_html.is_some(), "snippet": m.snippet(140)
    })
}

fn classified_json(cm: &northbound_core::focus::ClassifiedMessage) -> Value {
    let mut v = msg_summary(&cm.message);
    v["bucket"] = json!(cm.classification.bucket.as_str());
    v["focus_reason"] = json!(cm.classification.reason);
    v["focus_source"] = json!(cm.classification.source);
    v
}

fn event_json(e: &CalendarEvent) -> Value {
    json!({
        "id": e.id, "calendar_id": e.calendar_id, "title": e.title,
        "start": e.start.to_rfc3339(), "end": e.end.to_rfc3339(),
        "all_day": e.all_day, "location": e.location, "description": e.description,
        "organizer": e.organizer,
        "attendees": e.attendees.iter().map(|a| json!({ "email": a.email, "name": a.name })).collect::<Vec<_>>(),
        "is_online_meeting": e.is_online_meeting, "teams_join_url": e.teams_join_url
    })
}

fn draft_json(d: &Draft) -> Value {
    json!({
        "id": d.id, "account_id": d.account_id, "reply_to_message_id": d.reply_to_message_id,
        "to": d.to, "cc": d.cc, "subject": d.subject, "body_text": d.body_text,
        "body_html": d.body_html, "status": format!("{:?}", d.status).to_lowercase(),
        "created_by": d.created_by, "created_at": d.created_at.to_rfc3339(),
        "updated_at": d.updated_at.to_rfc3339(), "version": d.version
    })
}

fn tool(name: &str, desc: &str, schema: Value, read_only: bool) -> Value {
    json!({
        "name": name,
        "description": desc,
        "inputSchema": schema,
        "annotations": { "readOnlyHint": read_only, "openWorldHint": false }
    })
}

fn obj(props: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": props, "required": required })
}

fn tool_defs() -> Value {
    let empty = obj(json!({}), &[]);
    let account = obj(json!({ "account_id": { "type": "string" } }), &["account_id"]);
    json!({ "tools": [
        tool("list_mailboxes", "List all accounts.", empty.clone(), true),
        tool("list_folders", "List folders for an account.", account.clone(), true),
        tool("list_messages", "List recent messages in a folder, newest first.",
            obj(json!({ "account_id": { "type": "string" }, "folder": { "type": "string" }, "limit": { "type": "integer" } }), &["account_id", "folder"]), true),
        tool("search_messages", "Search subject, sender and body text.",
            obj(json!({ "query": { "type": "string" }, "limit": { "type": "integer" } }), &["query"]), true),
        tool("read_message", "Read one message in full (text + HTML bodies, focus classification).",
            obj(json!({ "id": { "type": "string" } }), &["id"]), true),
        tool("send_message", "Send a NEW message directly (not for drafts — drafts go through the Draft Queue and are only sent by the user in the desktop UI). With no live provider attached to this process the message is filed to the local Sent folder and the result says so.",
            obj(json!({ "account_id": { "type": "string" }, "to": { "type": "array", "items": { "type": "string" } },
                        "subject": { "type": "string" }, "body_text": { "type": "string" }, "body_html": { "type": "string" } }),
                &["account_id", "to", "subject", "body_text"]), false),
        tool("mark_read", "Mark a message read or unread.",
            obj(json!({ "id": { "type": "string" }, "read": { "type": "boolean" } }), &["id", "read"]), false),
        tool("list_calendars", "List all calendars in the unified view (Google, M365, local).", empty.clone(), true),
        tool("list_events", "List events across all calendars between from/to (RFC3339; default today..+7d).",
            obj(json!({ "from": { "type": "string" }, "to": { "type": "string" } }), &[]), true),
        tool("create_event", "Create a calendar event. make_teams_meeting=true on an M365 calendar creates a Teams meeting (Graph onlineMeeting on the event).",
            obj(json!({ "calendar_id": { "type": "string" }, "title": { "type": "string" },
                        "start": { "type": "string" }, "end": { "type": "string" },
                        "location": { "type": "string" }, "description": { "type": "string" },
                        "invitees": { "type": "array", "items": { "type": "string" } },
                        "make_teams_meeting": { "type": "boolean" } }),
                &["calendar_id", "title", "start", "end"]), false),
        tool("respond_to_event", "RSVP to an invitation: accepted | declined | tentative.",
            obj(json!({ "event_id": { "type": "string" }, "response": { "type": "string", "enum": ["accepted", "declined", "tentative"] } }), &["event_id", "response"]), false),
        tool("delete_event", "Delete a calendar event.",
            obj(json!({ "event_id": { "type": "string" } }), &["event_id"]), false),
        // ---- Focused Inbox (flagship) ----
        tool("get_focused_inbox", "FOCUSED INBOX: the messages that matter, each with an explainable focus_reason and focus_source. Start here instead of the raw inbox.",
            obj(json!({ "account_id": { "type": "string" }, "limit": { "type": "integer" } }), &["account_id"]), true),
        tool("get_other_inbox", "OTHER INBOX: bulk/automated/low-priority mail kept out of Focused, each with the reason it was filed there.",
            obj(json!({ "account_id": { "type": "string" }, "limit": { "type": "integer" } }), &["account_id"]), true),
        tool("triage_message", "Move one message to Focused or Other (bucket: focused|other). Recorded as an agent decision and fed into learning.",
            obj(json!({ "message_id": { "type": "string" }, "bucket": { "type": "string", "enum": ["focused", "other"] } }), &["message_id", "bucket"]), false),
        tool("get_focus_rules", "Read the current Focused Inbox rules.", empty.clone(), true),
        tool("set_focus_rules", "Replace the Focused Inbox rules wholesale. Fields: always_focus_senders, always_focus_domains, always_other_senders, always_other_domains, focus_keywords, other_keywords (arrays of strings), other_if_automated, focus_if_flagged (booleans).",
            obj(json!({ "rules": { "type": "object" } }), &["rules"]), false),
        tool("update_focus_rules", "Merge a partial update into the Focused Inbox rules (only the fields you pass change). Same fields as set_focus_rules.",
            obj(json!({ "rules": { "type": "object" } }), &["rules"]), false),
        tool("learn_from_feedback", "Record the user's triage feedback for a message (bucket: focused|other) so future mail from that sender is classified the same way.",
            obj(json!({ "message_id": { "type": "string" }, "bucket": { "type": "string", "enum": ["focused", "other"] } }), &["message_id", "bucket"]), false),
        tool("bulk_triage", "Classify every unclassified message in the account's Inbox. Returns focused/other counts.",
            account.clone(), false),
        tool("get_daily_digest", "Daily digest: focused unread count, other count, top focused senders, pending draft count, today's event count.",
            account.clone(), true),
        // ---- AI Draft Queue ----
        tool("create_draft", "Write a draft into the user's review queue. Drafts are NEVER sent by agents: the user reviews, edits and sends them in the desktop UI. created_by is recorded from your client identity.",
            obj(json!({ "account_id": { "type": "string" }, "to": { "type": "array", "items": { "type": "string" } },
                        "cc": { "type": "array", "items": { "type": "string" } },
                        "subject": { "type": "string" }, "body_text": { "type": "string" },
                        "body_html": { "type": "string" }, "reply_to_message_id": { "type": "string" } }),
                &["account_id", "to", "subject", "body_text"]), false),
        tool("list_drafts", "List drafts in the review queue, optionally filtered by status (pending|edited|approved|discarded|sent).",
            obj(json!({ "status": { "type": "string" } }), &[]), true),
        tool("get_draft", "Read one draft including its full version history.",
            obj(json!({ "id": { "type": "string" } }), &["id"]), true),
        tool("update_draft", "Edit a draft (creates a new version; status pending→edited). Fields: to, subject, body_text, body_html.",
            obj(json!({ "id": { "type": "string" }, "to": { "type": "array", "items": { "type": "string" } },
                        "subject": { "type": "string" }, "body_text": { "type": "string" }, "body_html": { "type": "string" } }),
                &["id"]), false),
        tool("approve_draft", "Mark a draft approved (ready). NOTE: approval here does NOT send it — by design only the user can send a draft, from the desktop UI.",
            obj(json!({ "id": { "type": "string" } }), &["id"]), false),
        tool("discard_draft", "Discard a draft in the queue.",
            obj(json!({ "id": { "type": "string" } }), &["id"]), false),
        // ---- VIP list ----
        tool("list_vips", "List the user's VIP senders. VIP mail always lands in Focused.", empty.clone(), true),
        tool("is_vip", "Check whether an email address is a VIP.",
            obj(json!({ "email": { "type": "string" } }), &["email"]), true),
        tool("add_vip", "Add a sender to the VIP list. IMPORTANT: marking a VIP is the USER's call — only call this when the user explicitly asked you to add this person.",
            obj(json!({ "email": { "type": "string" }, "name": { "type": "string" } }), &["email"]), false),
        tool("remove_vip", "Remove a sender from the VIP list.",
            obj(json!({ "email": { "type": "string" } }), &["email"]), false),
        // ---- Folders (parity with the app's folder management) ----
        tool("create_folder", "Create a folder (nested paths with '/', e.g. 'Projects/2026'). Mirrors to the provider on sync (IMAP CREATE / Graph mailFolders).",
            obj(json!({ "account_id": { "type": "string" }, "name": { "type": "string" } }), &["account_id", "name"]), false),
        tool("rename_folder", "Rename a folder; messages and subfolders move with it.",
            obj(json!({ "account_id": { "type": "string" }, "old_name": { "type": "string" }, "new_name": { "type": "string" } }), &["account_id", "old_name", "new_name"]), false),
        tool("delete_folder", "Delete a folder. Its messages are moved to Trash, never deleted.",
            obj(json!({ "account_id": { "type": "string" }, "name": { "type": "string" } }), &["account_id", "name"]), false),
        tool("move_message", "Move a message to another folder (same as drag-and-drop in the app).",
            obj(json!({ "id": { "type": "string" }, "folder": { "type": "string" } }), &["id", "folder"]), false),
        // ---- Calendar extras ----
        tool("get_freebusy", "Free/busy across ALL visible calendars (or the given calendar_ids) between from/to: busy intervals plus whether the whole window is free.",
            obj(json!({ "from": { "type": "string" }, "to": { "type": "string" }, "calendar_ids": { "type": "array", "items": { "type": "string" } } }), &["from", "to"]), true),
        // ---- Contacts / People (VIP status lives on the contact) ----
        tool("list_contacts", "List all contacts in the unified People view (local + Graph + Google People cache). Each entry includes is_vip.",
            obj(json!({ "group": { "type": "string" } }), &[]), true),
        tool("search_contacts", "Search contacts by name, email or org.",
            obj(json!({ "query": { "type": "string" } }), &["query"]), true),
        tool("get_contact", "Get one contact with its mail and meeting context (recent messages + upcoming events with them).",
            obj(json!({ "id": { "type": "string" } }), &["id"]), true),
        tool("create_contact", "Create a contact. Fields: name, emails[], phones[], org, notes, groups[].",
            obj(json!({ "name": { "type": "string" }, "emails": { "type": "array", "items": { "type": "string" } },
                        "phones": { "type": "array", "items": { "type": "string" } }, "org": { "type": "string" },
                        "notes": { "type": "string" }, "groups": { "type": "array", "items": { "type": "string" } } }), &["name"]), false),
        tool("update_contact", "Update a contact (fields passed replace). Same fields as create_contact, plus id.",
            obj(json!({ "id": { "type": "string" }, "name": { "type": "string" }, "emails": { "type": "array", "items": { "type": "string" } },
                        "phones": { "type": "array", "items": { "type": "string" } }, "org": { "type": "string" },
                        "notes": { "type": "string" }, "groups": { "type": "array", "items": { "type": "string" } } }), &["id"]), false),
        tool("delete_contact", "Delete a contact from the local cache (drive vCard export is the source of truth — re-export after changes).",
            obj(json!({ "id": { "type": "string" } }), &["id"]), false),
        tool("merge_contacts", "Merge duplicate contacts: drop_id is merged into keep_id (emails/phones/groups union, notes combined) and then deleted.",
            obj(json!({ "keep_id": { "type": "string" }, "drop_id": { "type": "string" } }), &["keep_id", "drop_id"]), false),
        tool("list_contact_groups", "List contact groups/lists.", empty.clone(), true),
        tool("set_contact_vip", "Mark/unmark a CONTACT as VIP (applies to all its addresses; their mail always lands in Focused). Marking a VIP is the user's call — only do this when the user asked.",
            obj(json!({ "id": { "type": "string" }, "vip": { "type": "boolean" } }), &["id", "vip"]), false),
        // ---- App settings (parity for theme; permissions are user-only by design) ----
        tool("get_app_settings", "Read non-secret app settings (theme, signature, defaults) from the settings store. MCP permissions are NOT readable/writable here — they are managed by the user in the app only.",
            empty.clone(), true),
        tool("list_signatures", "List email signatures (all accounts, or one account). Signatures are HTML; each account has one default, which is AUTOMATICALLY appended to every new email/draft for that account.",
            obj(json!({ "account_id": { "type": "string" } }), &[]), true),
        tool("get_signature", "Get one signature by account + name (or the account's default when name is omitted).",
            obj(json!({ "account_id": { "type": "string" }, "name": { "type": "string" } }), &["account_id"]), true),
        tool("set_signature", "Create/replace a named HTML signature for an account. make_default=true makes it the account default (auto-appended to every new email/draft).",
            obj(json!({ "account_id": { "type": "string" }, "name": { "type": "string" }, "html": { "type": "string" }, "make_default": { "type": "boolean" } }), &["account_id", "name", "html"]), false),
        tool("delete_signature", "Delete a named signature for an account.",
            obj(json!({ "account_id": { "type": "string" }, "name": { "type": "string" } }), &["account_id", "name"]), false),
        tool("set_theme", "Switch the app theme by name (must be one of the installed data-file themes).",
            obj(json!({ "theme": { "type": "string" } }), &["theme"]), false)
    ]})
}

impl Server {
    fn default_account(&self) -> Result<String> {
        let accounts = self.store.list_accounts()?;
        accounts
            .first()
            .map(|a| a.id.clone())
            .ok_or_else(|| anyhow::anyhow!("no accounts configured"))
    }

    fn account_arg(&self, args: &Value) -> Result<String> {
        let a = s(args, "account_id");
        if a.is_empty() {
            self.default_account()
        } else {
            Ok(a)
        }
    }

    /// Bob's signature rule: the sending account's DEFAULT signature is
    /// appended to every new email/draft automatically — no prompt, no
    /// toggle. Returns (body_text, body_html, signature_name).
    fn append_signature(&self, account_id: &str, text: &str, html: Option<String>) -> (String, Option<String>, Option<String>) {
        let Ok(Some(sig)) = self.store.default_signature(account_id) else {
            return (text.to_string(), html, None);
        };
        let sig_text = northbound_core::html::html_to_text(&sig.html);
        let sig_text = sig_text.trim().to_string();
        let already = html.as_deref().map(|h| h.contains(&sig.html)).unwrap_or(false)
            || (!sig_text.is_empty() && text.contains(&sig_text));
        if already {
            return (text.to_string(), html, Some(sig.name.clone()));
        }
        let new_text = if sig_text.is_empty() {
            text.to_string()
        } else {
            format!("{text}\n\n{sig_text}")
        };
        let new_html = Some(match html {
            Some(h) => format!("{h}<div class=\"northbound-signature\">{}</div>", sig.html),
            None => format!(
                "<p>{}</p><div class=\"northbound-signature\">{}</div>",
                text.replace('\n', "<br>"),
                sig.html
            ),
        });
        (new_text, new_html, Some(sig.name))
    }

    fn call_tool(&self, name: &str, args: &Value) -> Result<Value> {
        let store = &self.store;
        // MCP PERMISSIONS GATE — enforced on every call. Edited only by the
        // user in the app (Settings → MCP Permissions) or the Settings doc;
        // never through MCP itself. Safe defaults: read/write allowed,
        // destructive (send/delete class) denied until the user enables it.
        {
            let map: northbound_core::permissions::PermissionMap = store
                .get_setting("mcp_permissions")?
                .and_then(|j| serde_json::from_str(&j).ok())
                .unwrap_or_default();
            let client = self.client_name.lock().unwrap().clone();
            if !northbound_core::permissions::allowed(&map, &client, name) {
                anyhow::bail!(
                    "permission denied: tool '{name}' is not allowed for client '{client}'                      under the user's MCP permissions (Settings → MCP Permissions in the Northbound app).                      Destructive/send-class tools are off by default; the user can enable them there."
                );
            }
        }
        match name {
            "list_mailboxes" => Ok(json!({ "accounts": store.list_accounts()? })),
            "list_folders" => Ok(json!({ "folders": store.list_folders(&self.account_arg(args)?)? })),
            "list_messages" => {
                let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(25) as u32;
                let msgs = store.list_messages(&self.account_arg(args)?, &s(args, "folder"), limit)?;
                Ok(json!({ "messages": msgs.iter().map(msg_summary).collect::<Vec<_>>() }))
            }
            "search_messages" => {
                let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(25) as u32;
                let msgs = store.search_messages(&s(args, "query"), limit)?;
                Ok(json!({ "messages": msgs.iter().map(msg_summary).collect::<Vec<_>>() }))
            }
            "read_message" => {
                let m = store.get_message(&s(args, "id"))?.ok_or_else(|| anyhow::anyhow!("message not found"))?;
                let mut v = msg_summary(&m);
                v["body_text"] = json!(m.body_text);
                v["body_html"] = json!(m.body_html);
                let c = store.classify_message(&m)?;
                v["bucket"] = json!(c.bucket.as_str());
                v["focus_reason"] = json!(c.reason);
                v["focus_source"] = json!(c.source);
                v["sender_is_vip"] = json!(store.is_vip(&northbound_core::focus::extract_email(&m.sender))?);
                Ok(v)
            }
            "send_message" => {
                let account_id = self.account_arg(args)?;
                let id = format!("mcp-sent-{}", Utc::now().timestamp_millis());
                let (body_text, body_html, sig_name) = self.append_signature(
                    &account_id,
                    &s(args, "body_text"),
                    args.get("body_html").and_then(|v| v.as_str()).map(|x| x.to_string()),
                );
                let m = Message {
                    id: id.clone(),
                    account_id,
                    folder: "Sent".into(),
                    remote_id: None,
                    sender: "me".into(),
                    recipients: str_list(args, "to"),
                    subject: s(args, "subject"),
                    date: Utc::now(),
                    body_text,
                    body_html,
                    is_read: true,
                    is_flagged: false,
                    has_attachments: false,
                };
                store.upsert_message(&m)?;
                Ok(json!({ "status": "filed_to_sent_local_outbox", "id": id, "signature_appended": sig_name,
                            "note": "No live provider is attached to the MCP process in v1; the message is in the local Sent folder, not yet transmitted." }))
            }
            "mark_read" => {
                let read = args.get("read").and_then(|v| v.as_bool()).unwrap_or(true);
                Ok(json!({ "updated": store.set_message_read(&s(args, "id"), read)? }))
            }
            "list_calendars" => Ok(json!({ "calendars": store.list_calendars()? })),
            "list_events" => {
                let now = Utc::now();
                let from = parse_dt(args.get("from").and_then(|v| v.as_str()), now - chrono::Duration::days(1));
                let to = parse_dt(args.get("to").and_then(|v| v.as_str()), now + chrono::Duration::days(7));
                let filter = str_list(args, "calendar_ids");
                let cals = store.list_calendars()?;
                let events = store.list_events(from, to)?;
                let events: Vec<Value> = events.iter()
                    .filter(|e| filter.is_empty() || filter.contains(&e.calendar_id))
                    .map(|e| {
                        let mut v = event_json(e);
                        if let Some(c) = cals.iter().find(|c| c.id == e.calendar_id) {
                            v["calendar_name"] = json!(c.name);
                            v["calendar_source"] = json!(format!("{:?}", c.source).to_lowercase());
                            v["account_id"] = json!(c.account_id);
                        }
                        v
                    }).collect();
                Ok(json!({ "events": events }))
            }
            "create_event" => {
                let now = Utc::now();
                let new = NewEvent {
                    calendar_id: s(args, "calendar_id"),
                    title: s(args, "title"),
                    start: parse_dt(args.get("start").and_then(|v| v.as_str()), now),
                    end: parse_dt(args.get("end").and_then(|v| v.as_str()), now + chrono::Duration::hours(1)),
                    location: args.get("location").and_then(|v| v.as_str()).map(|x| x.to_string()),
                    description: args.get("description").and_then(|v| v.as_str()).map(|x| x.to_string()),
                    invitees: str_list(args, "invitees"),
                    make_teams_meeting: args.get("make_teams_meeting").and_then(|v| v.as_bool()).unwrap_or(false),
                };
                let ev = CalendarEvent {
                    id: format!("mcp-ev-{}", Utc::now().timestamp_millis()),
                    calendar_id: new.calendar_id.clone(),
                    title: new.title.clone(),
                    start: new.start,
                    end: new.end,
                    all_day: false,
                    location: new.location.clone(),
                    description: new.description.clone(),
                    organizer: None,
                    attendees: new.invitees.iter().map(|e| Attendee { email: e.clone(), name: None, response: ResponseStatus::NeedsAction }).collect(),
                    my_response: ResponseStatus::Organizer,
                    teams_join_url: None,
                    is_online_meeting: new.make_teams_meeting,
                };
                store.upsert_event(&ev)?;
                Ok(event_json(&ev))
            }
            "respond_to_event" => Ok(json!({ "updated": store.set_event_response(&s(args, "event_id"), northbound_core::store::resp_parse(&s(args, "response")))? })),
            "delete_event" => Ok(json!({ "deleted": store.delete_event(&s(args, "event_id"))? })),
            // Focused Inbox
            "get_focused_inbox" | "get_other_inbox" => {
                let bucket = if name == "get_focused_inbox" { Bucket::Focused } else { Bucket::Other };
                let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(50) as u32;
                let items = store.inbox_by_bucket(&self.account_arg(args)?, bucket, limit)?;
                Ok(json!({ "bucket": bucket.as_str(), "count": items.len(),
                           "messages": items.iter().map(classified_json).collect::<Vec<_>>() }))
            }
            "triage_message" => {
                let c = store.learn_from_feedback(&s(args, "message_id"), Bucket::parse(&s(args, "bucket")), "agent")?;
                Ok(json!({ "message_id": s(args, "message_id"), "bucket": c.bucket.as_str(), "reason": c.reason }))
            }
            "get_focus_rules" => Ok(json!({ "rules": store.get_focus_rules()? })),
            "set_focus_rules" => {
                let rules: FocusRules = serde_json::from_value(args.get("rules").cloned().unwrap_or(json!({})))
                    .map_err(|e| anyhow::anyhow!("invalid rules: {e}"))?;
                store.save_focus_rules(&rules)?;
                Ok(json!({ "rules": rules }))
            }
            "update_focus_rules" => {
                let mut current = serde_json::to_value(store.get_focus_rules()?)?;
                let patch = args.get("rules").cloned().unwrap_or(json!({}));
                if let (Some(dst), Some(src)) = (current.as_object_mut(), patch.as_object()) {
                    for (k, v) in src {
                        dst.insert(k.clone(), v.clone());
                    }
                }
                let rules: FocusRules = serde_json::from_value(current)
                    .map_err(|e| anyhow::anyhow!("invalid rules after merge: {e}"))?;
                store.save_focus_rules(&rules)?;
                Ok(json!({ "rules": rules }))
            }
            "learn_from_feedback" => {
                let c = store.learn_from_feedback(&s(args, "message_id"), Bucket::parse(&s(args, "bucket")), "manual")?;
                Ok(json!({ "message_id": s(args, "message_id"), "bucket": c.bucket.as_str(), "reason": c.reason }))
            }
            "bulk_triage" => {
                let (f, o) = store.bulk_triage(&self.account_arg(args)?)?;
                Ok(json!({ "focused": f, "other": o }))
            }
            "get_daily_digest" => {
                let d = store.daily_digest(&self.account_arg(args)?)?;
                Ok(serde_json::to_value(d)?)
            }
            // Draft Queue
            "create_draft" => {
                let client = self.client_name.lock().unwrap().clone();
                let now = Utc::now();
                let reply = args.get("reply_to_message_id").and_then(|v| v.as_str()).map(|x| x.to_string());
                let mut subject = s(args, "subject");
                if let Some(rid) = &reply {
                    if let Some(orig) = store.get_message(rid)? {
                        if subject.is_empty() {
                            subject = format!("Re: {}", orig.subject);
                        }
                    }
                }
                let account_id = self.account_arg(args)?;
                let (body_text, body_html, sig_name) = self.append_signature(
                    &account_id,
                    &s(args, "body_text"),
                    args.get("body_html").and_then(|v| v.as_str()).map(|x| x.to_string()),
                );
                let d = Draft {
                    id: format!("draft-{}", now.timestamp_millis()),
                    account_id,
                    reply_to_message_id: reply,
                    to: str_list(args, "to"),
                    cc: str_list(args, "cc"),
                    subject,
                    body_text,
                    body_html,
                    status: DraftStatus::Pending,
                    created_by: client,
                    created_at: now,
                    updated_at: now,
                    version: 1,
                };
                let d = store.create_draft(&d)?;
                let mut v = draft_json(&d);
                v["signature_appended"] = json!(sig_name);
                Ok(v)
            }
            "list_drafts" => {
                let status = match args.get("status").and_then(|v| v.as_str()) {
                    Some("pending") => Some(DraftStatus::Pending),
                    Some("edited") => Some(DraftStatus::Edited),
                    Some("approved") => Some(DraftStatus::Approved),
                    Some("discarded") => Some(DraftStatus::Discarded),
                    Some("sent") => Some(DraftStatus::Sent),
                    _ => None,
                };
                let drafts = store.list_drafts(status)?;
                Ok(json!({ "drafts": drafts.iter().map(draft_json).collect::<Vec<_>>() }))
            }
            "get_draft" => {
                let d = store.get_draft(&s(args, "id"))?.ok_or_else(|| anyhow::anyhow!("draft not found"))?;
                let mut v = draft_json(&d);
                let versions = store.draft_versions(&d.id)?;
                v["versions"] = json!(versions.iter().map(|ver| json!({
                    "version": ver.version, "subject": ver.subject, "body_text": ver.body_text,
                    "body_html": ver.body_html, "edited_by": ver.edited_by,
                    "created_at": ver.created_at.to_rfc3339()
                })).collect::<Vec<_>>());
                Ok(v)
            }
            "update_draft" => {
                let editor = format!("agent:{}", self.client_name.lock().unwrap());
                let d = store.update_draft(
                    &s(args, "id"),
                    args.get("to").map(|_| str_list(args, "to")),
                    args.get("subject").and_then(|v| v.as_str()).map(|x| x.to_string()),
                    args.get("body_text").and_then(|v| v.as_str()).map(|x| x.to_string()),
                    args.get("body_html").map(|v| v.as_str().map(|x| x.to_string())),
                    &editor,
                )?.ok_or_else(|| anyhow::anyhow!("draft not found"))?;
                Ok(draft_json(&d))
            }
            "approve_draft" => {
                let ok = store.set_draft_status(&s(args, "id"), DraftStatus::Approved)?;
                Ok(json!({ "updated": ok,
                           "note": "Marked approved (ready). NOT sent: only the user can send a draft, from the Northbound desktop UI." }))
            }
            "discard_draft" => Ok(json!({ "updated": store.set_draft_status(&s(args, "id"), DraftStatus::Discarded)? })),
            // VIP
            "list_vips" => Ok(json!({ "vips": store.list_vips()? })),
            "is_vip" => Ok(json!({ "email": s(args, "email"), "is_vip": store.is_vip(&s(args, "email"))? })),
            "add_vip" => {
                let client = self.client_name.lock().unwrap().clone();
                let entry = store.add_vip(&s(args, "email"), args.get("name").and_then(|v| v.as_str()).map(|x| x.to_string()), &format!("agent:{client}"))?;
                Ok(json!({ "vip": entry,
                           "note": "VIP marking is the user's call; this was recorded as agent-added. The user can remove it in Settings." }))
            }
            "remove_vip" => Ok(json!({ "removed": store.remove_vip(&s(args, "email"))? })),
            "create_folder" => {
                let f = store.create_folder(&self.account_arg(args)?, &s(args, "name"))?;
                Ok(json!({ "folder": f, "note": "Created locally; mirrors to the provider (IMAP CREATE / Graph mailFolders) on the next folder sync." }))
            }
            "rename_folder" => {
                store.rename_folder(&self.account_arg(args)?, &s(args, "old_name"), &s(args, "new_name"))?;
                Ok(json!({ "renamed": true }))
            }
            "delete_folder" => {
                store.delete_folder(&self.account_arg(args)?, &s(args, "name"))?;
                Ok(json!({ "deleted": true, "note": "Messages were moved to Trash, not deleted." }))
            }
            "move_message" => Ok(json!({ "moved": store.move_message(&s(args, "id"), &s(args, "folder"))? })),
            "get_freebusy" => {
                let now = Utc::now();
                let from = parse_dt(args.get("from").and_then(|v| v.as_str()), now);
                let to = parse_dt(args.get("to").and_then(|v| v.as_str()), now + chrono::Duration::hours(1));
                let filter = str_list(args, "calendar_ids");
                let events = store.list_events(from, to)?;
                let busy: Vec<Value> = events.iter()
                    .filter(|e| filter.is_empty() || filter.contains(&e.calendar_id))
                    .map(|e| json!({ "calendar_id": e.calendar_id, "title": e.title,
                                      "start": e.start.to_rfc3339(), "end": e.end.to_rfc3339() }))
                    .collect();
                Ok(json!({ "free": busy.is_empty(), "busy": busy }))
            }
            "list_contacts" => {
                let group = s(args, "group");
                let mut out = Vec::new();
                for c in store.list_contacts()? {
                    if !group.is_empty() && !c.groups.contains(&group) { continue; }
                    let mut v = serde_json::to_value(&c)?;
                    v["is_vip"] = json!(store.contact_is_vip(&c)?);
                    out.push(v);
                }
                Ok(json!({ "contacts": out }))
            }
            "search_contacts" => {
                let mut out = Vec::new();
                for c in store.search_contacts(&s(args, "query"))? {
                    let mut v = serde_json::to_value(&c)?;
                    v["is_vip"] = json!(store.contact_is_vip(&c)?);
                    out.push(v);
                }
                Ok(json!({ "contacts": out }))
            }
            "get_contact" => {
                let c = store.get_contact(&s(args, "id"))?.ok_or_else(|| anyhow::anyhow!("contact not found"))?;
                let mut v = serde_json::to_value(&c)?;
                v["is_vip"] = json!(store.contact_is_vip(&c)?);
                let mail: Vec<Value> = c.emails.iter()
                    .flat_map(|e| store.search_messages(e, 10).unwrap_or_default())
                    .map(|m| msg_summary(&m)).collect();
                v["recent_mail"] = json!(mail);
                let now = Utc::now();
                let meetings: Vec<Value> = store.list_events(now - chrono::Duration::days(30), now + chrono::Duration::days(60))?
                    .iter()
                    .filter(|e| e.attendees.iter().any(|a| c.emails.iter().any(|em| em.eq_ignore_ascii_case(&a.email))))
                    .map(event_json).collect();
                v["meetings"] = json!(meetings);
                Ok(v)
            }
            "create_contact" => {
                let c = northbound_core::Contact {
                    id: format!("contact-{}", Utc::now().timestamp_millis()),
                    name: s(args, "name"),
                    emails: str_list(args, "emails"),
                    phones: str_list(args, "phones"),
                    org: args.get("org").and_then(|v| v.as_str()).map(|x| x.to_string()),
                    notes: s(args, "notes"),
                    groups: str_list(args, "groups"),
                    source: "local".into(),
                    remote_id: None,
                    custom: Default::default(),
                    updated_at: Utc::now(),
                };
                store.upsert_contact(&c)?;
                Ok(serde_json::to_value(&c)?)
            }
            "update_contact" => {
                let mut c = store.get_contact(&s(args, "id"))?.ok_or_else(|| anyhow::anyhow!("contact not found"))?;
                if args.get("name").is_some() { c.name = s(args, "name"); }
                if args.get("emails").is_some() { c.emails = str_list(args, "emails"); }
                if args.get("phones").is_some() { c.phones = str_list(args, "phones"); }
                if args.get("org").is_some() { c.org = args.get("org").and_then(|v| v.as_str()).map(|x| x.to_string()); }
                if args.get("notes").is_some() { c.notes = s(args, "notes"); }
                if args.get("groups").is_some() { c.groups = str_list(args, "groups"); }
                c.updated_at = Utc::now();
                store.upsert_contact(&c)?;
                Ok(serde_json::to_value(&c)?)
            }
            "delete_contact" => Ok(json!({ "deleted": store.delete_contact(&s(args, "id"))? })),
            "merge_contacts" => {
                let merged = store.merge_contacts(&s(args, "keep_id"), &s(args, "drop_id"))?;
                Ok(json!({ "merged": merged }))
            }
            "list_contact_groups" => Ok(json!({ "groups": store.list_contact_groups()? })),
            "set_contact_vip" => {
                let c = store.get_contact(&s(args, "id"))?.ok_or_else(|| anyhow::anyhow!("contact not found"))?;
                let vip = args.get("vip").and_then(|v| v.as_bool()).unwrap_or(false);
                let client = self.client_name.lock().unwrap().clone();
                store.set_contact_vip(&c, vip, &format!("agent:{client}"))?;
                Ok(json!({ "contact_id": c.id, "is_vip": vip,
                            "note": "VIP marking is the user's call; recorded as agent-set and removable in Settings/People." }))
            }
            "list_signatures" => {
                let acct = args.get("account_id").and_then(|v| v.as_str());
                Ok(json!({ "signatures": store.list_signatures(acct)? }))
            }
            "get_signature" => {
                let acct = self.account_arg(args)?;
                let name = s(args, "name");
                let sig = if name.is_empty() { store.default_signature(&acct)? } else { store.get_signature(&acct, &name)? };
                Ok(json!({ "signature": sig }))
            }
            "set_signature" => {
                let sig = northbound_core::signatures::Signature {
                    account_id: self.account_arg(args)?,
                    name: s(args, "name"),
                    html: s(args, "html"),
                    is_default: false,
                };
                let make_default = args.get("make_default").and_then(|v| v.as_bool()).unwrap_or(false);
                let saved = store.set_signature(sig, make_default)?;
                Ok(serde_json::to_value(&saved)?)
            }
            "delete_signature" => Ok(json!({ "deleted": store.delete_signature(&self.account_arg(args)?, &s(args, "name"))? })),
            "get_app_settings" => {
                Ok(json!({
                    "theme": store.get_setting("theme")?,
                    "signature": store.get_setting("signature")?,
                    "contacts_drive": store.get_setting("contacts_drive")?,
                    "note": "MCP permissions are managed by the user in the app only and are not exposed here."
                }))
            }
            "set_theme" => {
                store.set_setting("theme", &s(args, "theme"))?;
                Ok(json!({ "theme": s(args, "theme"), "note": "The app adopts the stored theme on next launch/refresh." }))
            }
            other => anyhow::bail!("__unknown_tool__:{other}"),
        }
    }

    /// Handle one JSON-RPC request value. Returns None for notifications.
    fn handle(&self, req: &Value) -> Option<Value> {
        if req.is_array() {
            // JSON-RPC batching was removed in spec 2025-06-18+.
            return Some(json!({ "jsonrpc": "2.0", "id": null,
                "error": { "code": -32600, "message": "JSON-RPC batching is not supported (removed in MCP 2025-06-18)" } }));
        }
        let id = req.get("id").cloned().unwrap_or(Value::Null);
        let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
        // Stateless tolerance (SEP-2575 style): remember client identity from _meta too.
        if let Some(name) = req
            .get("_meta")
            .and_then(|m| m.get("clientInfo"))
            .and_then(|c| c.get("name"))
            .and_then(|n| n.as_str())
        {
            *self.client_name.lock().unwrap() = name.to_string();
        }
        let result: Value = match method {
            "initialize" => {
                let params = req.get("params").cloned().unwrap_or(json!({}));
                if let Some(name) = params.get("clientInfo").and_then(|c| c.get("name")).and_then(|n| n.as_str()) {
                    *self.client_name.lock().unwrap() = name.to_string();
                }
                let requested = params.get("protocolVersion").and_then(|v| v.as_str()).unwrap_or(LATEST_VERSION);
                let negotiated = if SUPPORTED_VERSIONS.contains(&requested) { requested } else { LATEST_VERSION };
                json!({
                    "protocolVersion": negotiated,
                    "capabilities": { "tools": { "listChanged": false } },
                    "serverInfo": { "name": "northbound", "title": "Northbound Mail & Calendar", "version": env!("CARGO_PKG_VERSION") },
                    "instructions": "Northbound mail, calendar, Focused Inbox, Draft Queue and VIP tools. Start inbox work with get_focused_inbox / get_daily_digest. Drafts you create are never sent by agents — the user sends them from the desktop UI."
                })
            }
            "ping" => json!({}),
            "tools/list" => tool_defs(),
            "tools/call" => {
                let params = req.get("params").cloned().unwrap_or(json!({}));
                let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or(json!({}));
                match self.call_tool(name, &args) {
                    Ok(v) => {
                        let mut res = json!({
                            "content": [{ "type": "text", "text": serde_json::to_string_pretty(&v).unwrap() }],
                            "isError": false
                        });
                        res["structuredContent"] = v;
                        res
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        if let Some(tool_name) = msg.strip_prefix("__unknown_tool__:") {
                            return Some(json!({ "jsonrpc": "2.0", "id": id,
                                "error": { "code": -32602, "message": format!("Unknown tool: {tool_name}") } }));
                        }
                        json!({
                            "content": [{ "type": "text", "text": format!("error: {msg}") }],
                            "isError": true
                        })
                    }
                }
            }
            "resources/list" => json!({ "resources": [] }),
            "prompts/list" => json!({ "prompts": [] }),
            _ => {
                if id.is_null() {
                    return None;
                }
                return Some(json!({ "jsonrpc": "2.0", "id": id,
                    "error": { "code": -32601, "message": format!("Method not found: {method}") } }));
            }
        };
        if id.is_null() {
            return None; // notification
        }
        Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
    }
}

fn open_server() -> Result<Server> {
    let store = Arc::new(Store::open(&db_path())?);
    if store.is_empty()? {
        northbound_core::demo::seed_demo(&store)?;
    }
    Ok(Server { store, client_name: Mutex::new("unknown-mcp-client".to_string()) })
}

fn run_stdio(server: Arc<Server>) -> Result<()> {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(_) => continue,
        };
        if let Some(resp) = server.handle(&req) {
            writeln!(stdout, "{resp}")?;
            stdout.flush()?;
        }
    }
    Ok(())
}

async fn run_http(server: Arc<Server>, port: u16) -> Result<()> {
    use axum::{extract::State, http::{HeaderMap, StatusCode}, response::IntoResponse, routing::post, Json, Router};
    #[derive(Clone)]
    struct HttpState {
        server: Arc<Server>,
    }
    async fn mcp_post(
        State(st): State<HttpState>,
        headers: HeaderMap,
        Json(req): Json<Value>,
    ) -> impl IntoResponse {
        // Streamable HTTP: validate the negotiated-version header when present.
        if let Some(v) = headers.get("mcp-protocol-version").and_then(|h| h.to_str().ok()) {
            if !SUPPORTED_VERSIONS.contains(&v) {
                return (StatusCode::BAD_REQUEST, Json(json!({ "error": format!("unsupported MCP-Protocol-Version: {v}") }))).into_response();
            }
        }
        match st.server.handle(&req) {
            Some(resp) => (StatusCode::OK, Json(resp)).into_response(),
            None => StatusCode::ACCEPTED.into_response(),
        }
    }
    async fn method_not_allowed() -> impl IntoResponse {
        StatusCode::METHOD_NOT_ALLOWED
    }
    let app = Router::new()
        .route("/mcp", post(mcp_post).get(method_not_allowed).delete(method_not_allowed))
        .with_state(HttpState { server });
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    eprintln!("northbound-mcp: Streamable HTTP on http://127.0.0.1:{port}/mcp");
    axum::serve(listener, app).await?;
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let server = Arc::new(open_server()?);
    let args: Vec<String> = std::env::args().collect();
    let http_port: Option<u16> = args
        .windows(2)
        .find(|w| w[0] == "--http")
        .and_then(|w| w[1].parse().ok())
        .or_else(|| std::env::var("NORTHBOUND_MCP_HTTP_PORT").ok().and_then(|v| v.parse().ok()));
    match http_port {
        Some(port) => {
            let stdio_server = server.clone();
            let stdio = tokio::task::spawn_blocking(move || run_stdio(stdio_server));
            tokio::select! {
                r = run_http(server, port) => r?,
                r = stdio => { r??; }
            }
            Ok(())
        }
        None => run_stdio(server),
    }
}
