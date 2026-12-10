//! The Northbound Settings document: ALL app settings live in ONE
//! human-readable Markdown file in the user's cloud drive (Google Drive or
//! OneDrive, their pick), e.g. `<drive>/Northbound/Settings.md`.
//!
//! - The app reads it on start and adopts it.
//! - The app watches it (mtime poll) — hand-edits in the drive are adopted.
//! - The app writes it back when settings change in the UI.
//! - The user can edit it by hand; it is plain Markdown with `##` sections
//!   and `- key: value` lines.
//!
//! HARD RULE: this file holds SETTINGS ONLY. Credentials, tokens, passwords
//! and OAuth secrets NEVER go in it — secrets live only in the OS keychain.
//! The parser enforces this: any key whose name smells like a secret
//! (password / token / secret / api_key / credential) is dropped on load and
//! never written, and the serializer refuses to emit one.
//!
//! Format (see examples/northbound-settings.md in the repo):
//!
//! ```markdown
//! # Northbound Settings
//! ## Theme
//! - theme: Dark
//! ## Focus Rules
//! - focus_senders: boss@example.com
//! - other_keywords: newsletter, unsubscribe
//! ## VIP
//! - ada@example.com | Ada Lovelace
//! ## MCP Permissions
//! - server_enabled: true
//! - tool.send_message: deny
//! - client.Claude Desktop.drafts: allow
//! ## Signatures
//! - default: |
//!   Best, Bob
//! ## Accounts
//! - work | microsoft365 | bob@example.com
//! ## Defaults
//! - contacts_drive: google
//! - nav_collapsed: false
//! ```

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::focus::FocusRules;
use crate::store_ext::VipEntry;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SettingsDoc {
    pub theme: Option<String>,
    pub focus_rules: FocusRules,
    pub vips: Vec<VipEntry>,
    /// MCP permission lines, kept verbatim: "tool.<name>" → allow/deny,
    /// "client.<client>.<category|tool>" → allow/deny, plus server_enabled.
    pub mcp: BTreeMap<String, String>,
    pub signatures: BTreeMap<String, String>,
    /// Non-secret account descriptors: (label, kind, address).
    pub accounts: Vec<(String, String, String)>,
    pub defaults: BTreeMap<String, String>,
    /// Keys dropped by the secret guard on load (for a visible warning).
    pub dropped_secret_keys: Vec<String>,
}

fn is_secret_key(k: &str) -> bool {
    let k = k.to_lowercase();
    ["password", "passwd", "token", "secret", "api_key", "apikey", "credential", "oauth"]
        .iter()
        .any(|s| k.contains(s))
}

fn list(v: &str) -> Vec<String> {
    v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

impl SettingsDoc {
    pub fn to_markdown(&self) -> String {
        let mut m = String::from("# Northbound Settings\n\n<!-- Settings only. NEVER put passwords, tokens or OAuth secrets in this file — secrets live in the OS keychain. -->\n");
        m.push_str("\n## Theme\n");
        if let Some(t) = &self.theme {
            m.push_str(&format!("- theme: {t}\n"));
        }
        let r = &self.focus_rules;
        m.push_str("\n## Focus Rules\n");
        m.push_str(&format!("- focus_senders: {}\n", r.always_focus_senders.join(", ")));
        m.push_str(&format!("- focus_domains: {}\n", r.always_focus_domains.join(", ")));
        m.push_str(&format!("- other_senders: {}\n", r.always_other_senders.join(", ")));
        m.push_str(&format!("- other_domains: {}\n", r.always_other_domains.join(", ")));
        m.push_str(&format!("- focus_keywords: {}\n", r.focus_keywords.join(", ")));
        m.push_str(&format!("- other_keywords: {}\n", r.other_keywords.join(", ")));
        m.push_str(&format!("- other_if_automated: {}\n", r.other_if_automated));
        m.push_str(&format!("- focus_if_flagged: {}\n", r.focus_if_flagged));
        m.push_str("\n## VIP\n");
        for v in &self.vips {
            match &v.name {
                Some(n) => m.push_str(&format!("- {} | {}\n", v.email, n)),
                None => m.push_str(&format!("- {}\n", v.email)),
            }
        }
        m.push_str("\n## MCP Permissions\n");
        for (k, v) in &self.mcp {
            if is_secret_key(k) {
                continue; // serializer refuses secrets, always
            }
            m.push_str(&format!("- {k}: {v}\n"));
        }
        m.push_str("\n## Signatures\n");
        for (k, v) in &self.signatures {
            m.push_str(&format!("- {k}: |\n"));
            for line in v.lines() {
                m.push_str(&format!("  {line}\n"));
            }
        }
        m.push_str("\n## Accounts\n");
        for (label, kind, addr) in &self.accounts {
            m.push_str(&format!("- {label} | {kind} | {addr}\n"));
        }
        m.push_str("\n## Defaults\n");
        for (k, v) in &self.defaults {
            if is_secret_key(k) {
                continue;
            }
            m.push_str(&format!("- {k}: {v}\n"));
        }
        m
    }

    pub fn from_markdown(text: &str) -> Self {
        let mut doc = SettingsDoc::default();
        let mut section = String::new();
        let mut sig_key: Option<String> = None;
        for raw in text.lines() {
            let line = raw.trim_end();
            if let Some(h) = line.strip_prefix("## ") {
                section = h.trim().to_lowercase();
                sig_key = None;
                continue;
            }
            if line.starts_with("# ") || line.starts_with("<!--") {
                continue;
            }
            // signature block lines are indented under "- name: |"
            if section == "signatures" {
                if let Some(rest) = line.strip_prefix("- ") {
                    if let Some((k, _)) = rest.split_once(':') {
                        sig_key = Some(k.trim().to_string());
                        doc.signatures.entry(k.trim().to_string()).or_default();
                        continue;
                    }
                }
                if let (Some(k), Some(content)) = (&sig_key, line.strip_prefix("  ")) {
                    let e = doc.signatures.get_mut(k).unwrap();
                    if !e.is_empty() {
                        e.push('\n');
                    }
                    e.push_str(content);
                    continue;
                }
            }
            let Some(rest) = line.strip_prefix("- ") else { continue };
            match section.as_str() {
                "theme" => {
                    if let Some((_, v)) = rest.split_once(':') {
                        doc.theme = Some(v.trim().to_string());
                    }
                }
                "focus rules" => {
                    if let Some((k, v)) = rest.split_once(':') {
                        let (k, v) = (k.trim(), v.trim());
                        if is_secret_key(k) {
                            doc.dropped_secret_keys.push(k.to_string());
                            continue;
                        }
                        match k {
                            "focus_senders" => doc.focus_rules.always_focus_senders = list(v),
                            "focus_domains" => doc.focus_rules.always_focus_domains = list(v),
                            "other_senders" => doc.focus_rules.always_other_senders = list(v),
                            "other_domains" => doc.focus_rules.always_other_domains = list(v),
                            "focus_keywords" => doc.focus_rules.focus_keywords = list(v),
                            "other_keywords" => doc.focus_rules.other_keywords = list(v),
                            "other_if_automated" => doc.focus_rules.other_if_automated = v == "true",
                            "focus_if_flagged" => doc.focus_rules.focus_if_flagged = v == "true",
                            _ => {}
                        }
                    }
                }
                "vip" => {
                    let (email, name) = match rest.split_once('|') {
                        Some((e, n)) => (e.trim().to_string(), Some(n.trim().to_string())),
                        None => (rest.trim().to_string(), None),
                    };
                    if email.contains('@') {
                        doc.vips.push(VipEntry { email, name, added_by: "settings-doc".into() });
                    }
                }
                "mcp permissions" => {
                    if let Some((k, v)) = rest.split_once(':') {
                        let k = k.trim();
                        if is_secret_key(k) {
                            doc.dropped_secret_keys.push(k.to_string());
                            continue;
                        }
                        doc.mcp.insert(k.to_string(), v.trim().to_string());
                    }
                }
                "accounts" => {
                    let parts: Vec<&str> = rest.split('|').map(|s| s.trim()).collect();
                    if parts.len() == 3 {
                        doc.accounts.push((parts[0].into(), parts[1].into(), parts[2].into()));
                    }
                }
                "defaults" => {
                    if let Some((k, v)) = rest.split_once(':') {
                        let k = k.trim();
                        if is_secret_key(k) {
                            doc.dropped_secret_keys.push(k.to_string());
                            continue;
                        }
                        doc.defaults.insert(k.to_string(), v.trim().to_string());
                    }
                }
                _ => {}
            }
        }
        doc
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_secret_guard() {
        let mut d = SettingsDoc::default();
        d.theme = Some("Dark".into());
        d.focus_rules.always_focus_senders = vec!["boss@example.com".into()];
        d.vips.push(VipEntry { email: "ada@example.com".into(), name: Some("Ada".into()), added_by: "user".into() });
        d.mcp.insert("server_enabled".into(), "true".into());
        d.mcp.insert("tool.send_message".into(), "deny".into());
        d.signatures.insert("default".into(), "Best,\nBob".into());
        d.defaults.insert("contacts_drive".into(), "google".into());
        let md = d.to_markdown();
        let back = SettingsDoc::from_markdown(&md);
        assert_eq!(back.theme.as_deref(), Some("Dark"));
        assert_eq!(back.focus_rules.always_focus_senders, vec!["boss@example.com".to_string()]);
        assert_eq!(back.vips.len(), 1);
        assert_eq!(back.mcp.get("tool.send_message").map(|s| s.as_str()), Some("deny"));
        assert_eq!(back.signatures.get("default").map(|s| s.as_str()), Some("Best,\nBob"));
        // a hand-edited secret is dropped, never adopted
        let evil = SettingsDoc::from_markdown("## Defaults\n- api_token: hunter2\n");
        assert!(evil.defaults.is_empty());
        assert_eq!(evil.dropped_secret_keys, vec!["api_token".to_string()]);
    }
}
