//! Drive-backed contact storage: export/import contacts as open files in a
//! folder that lives in the user's cloud drive (Google Drive / OneDrive
//! synced folder, or any folder path). Layout:
//!
//! ```text
//! <drive>/Northbound/Contacts/<slug>.vcf    — the contact (vCard 3.0)
//! <drive>/Northbound/Contacts/<slug>.md     — notes / context / custom fields
//! ```
//!
//! vCard is the interchange truth for the contact fields; the Markdown file
//! carries the human context (notes, VIP flag, groups, custom fields) in a
//! readable form. Both are plain files the user owns — readable and editable
//! outside Northbound.

use anyhow::Result;
use std::path::{Path, PathBuf};

use crate::contacts::Contact;

pub fn slug(name: &str, id: &str) -> String {
    let base: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if base.is_empty() {
        format!("contact-{}", &id[..id.len().min(8)])
    } else {
        base
    }
}

pub fn to_vcard(c: &Contact) -> String {
    let mut v = String::from("BEGIN:VCARD\r\nVERSION:3.0\r\n");
    v.push_str(&format!("FN:{}\r\n", c.name));
    v.push_str(&format!("UID:{}\r\n", c.id));
    for e in &c.emails {
        v.push_str(&format!("EMAIL;TYPE=INTERNET:{}\r\n", e));
    }
    for p in &c.phones {
        v.push_str(&format!("TEL;TYPE=VOICE:{}\r\n", p));
    }
    if let Some(o) = &c.org {
        v.push_str(&format!("ORG:{}\r\n", o));
    }
    if !c.groups.is_empty() {
        v.push_str(&format!("CATEGORIES:{}\r\n", c.groups.join(",")));
    }
    v.push_str(&format!("REV:{}\r\n", c.updated_at.format("%Y%m%dT%H%M%SZ")));
    v.push_str("END:VCARD\r\n");
    v
}

pub fn to_markdown(c: &Contact, is_vip: bool) -> String {
    let mut m = format!("# {}\n\n", c.name);
    if is_vip {
        m.push_str("★ **VIP** — this person's mail always lands in Focused.\n\n");
    }
    for e in &c.emails {
        m.push_str(&format!("- Email: {}\n", e));
    }
    for p in &c.phones {
        m.push_str(&format!("- Phone: {}\n", p));
    }
    if let Some(o) = &c.org {
        m.push_str(&format!("- Org: {}\n", o));
    }
    if !c.groups.is_empty() {
        m.push_str(&format!("- Groups: {}\n", c.groups.join(", ")));
    }
    m.push_str(&format!("- Source: {}\n", c.source));
    for (k, val) in &c.custom {
        m.push_str(&format!("- {}: {}\n", k, val));
    }
    m.push_str("\n## Notes\n\n");
    m.push_str(if c.notes.is_empty() { "_(no notes yet)_" } else { &c.notes });
    m.push('\n');
    m
}

/// Minimal vCard reader (FN / EMAIL / TEL / ORG / CATEGORIES / UID) — enough
/// to re-import what we (or another contacts app) exported.
pub fn from_vcard(text: &str, fallback_id: &str) -> Option<Contact> {
    let mut c = Contact {
        id: fallback_id.to_string(),
        name: String::new(),
        emails: Vec::new(),
        phones: Vec::new(),
        org: None,
        notes: String::new(),
        groups: Vec::new(),
        source: "drive".to_string(),
        remote_id: None,
        custom: Default::default(),
        updated_at: chrono::Utc::now(),
    };
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if let Some(v) = line.strip_prefix("FN:") {
            c.name = v.to_string();
        } else if line.starts_with("EMAIL") {
            if let Some((_, v)) = line.split_once(':') {
                c.emails.push(v.trim().to_string());
            }
        } else if line.starts_with("TEL") {
            if let Some((_, v)) = line.split_once(':') {
                c.phones.push(v.trim().to_string());
            }
        } else if let Some(v) = line.strip_prefix("ORG:") {
            c.org = Some(v.to_string());
        } else if let Some(v) = line.strip_prefix("UID:") {
            c.id = v.to_string();
        } else if let Some(v) = line.strip_prefix("CATEGORIES:") {
            c.groups = v.split(',').map(|s| s.trim().to_string()).collect();
        }
    }
    if c.name.is_empty() {
        None
    } else {
        Some(c)
    }
}

/// Write all contacts into `<drive_root>/Northbound/Contacts/`.
/// Returns the directory written.
pub fn export_contacts(drive_root: &Path, contacts: &[(Contact, bool)]) -> Result<PathBuf> {
    let dir = drive_root.join("Northbound").join("Contacts");
    std::fs::create_dir_all(&dir)?;
    for (c, vip) in contacts {
        let s = slug(&c.name, &c.id);
        std::fs::write(dir.join(format!("{s}.vcf")), to_vcard(c))?;
        std::fs::write(dir.join(format!("{s}.md")), to_markdown(c, *vip))?;
    }
    Ok(dir)
}

/// Read every .vcf in `<drive_root>/Northbound/Contacts/` back as contacts.
pub fn import_contacts(drive_root: &Path) -> Result<Vec<Contact>> {
    let dir = drive_root.join("Northbound").join("Contacts");
    let mut out = Vec::new();
    if !dir.exists() {
        return Ok(out);
    }
    for entry in std::fs::read_dir(&dir)? {
        let p = entry?.path();
        if p.extension().map(|e| e == "vcf").unwrap_or(false) {
            let text = std::fs::read_to_string(&p)?;
            let stem = p.file_stem().unwrap().to_string_lossy().to_string();
            if let Some(c) = from_vcard(&text, &stem) {
                out.push(c);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contacts::Contact;

    #[test]
    fn vcard_roundtrip() {
        let c = Contact {
            id: "c1".into(),
            name: "Ada Lovelace".into(),
            emails: vec!["ada@example.com".into()],
            phones: vec![],
            org: Some("Analytical Engines Ltd".into()),
            notes: String::new(),
            groups: vec!["Team".into()],
            source: "local".into(),
            remote_id: None,
            custom: Default::default(),
            updated_at: chrono::Utc::now(),
        };
        let back = from_vcard(&to_vcard(&c), "x").unwrap();
        assert_eq!(back.name, "Ada Lovelace");
        assert_eq!(back.emails, vec!["ada@example.com".to_string()]);
        assert_eq!(back.groups, vec!["Team".to_string()]);
    }
}
