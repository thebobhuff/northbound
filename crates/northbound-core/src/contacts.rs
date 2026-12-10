//! Contacts (People). The local SQLite tables here are a CACHE/INDEX.
//!
//! Storage model (per product decision): the source of truth for contacts
//! and their context (notes, history, VIP status, custom fields) is the
//! user's own cloud drive — Google Drive or OneDrive, user's pick — as open
//! files: one vCard (.vcf) + one Markdown context file per contact under a
//! `Northbound/Contacts/` folder (see contacts_drive.rs). The app reads the
//! drive folder into this cache, writes changes back out as vCard/Markdown,
//! and ALSO syncs with the account providers (Microsoft Graph contacts,
//! Google People) where the provider supports it. Nothing about a contact
//! is locked inside the app: delete Northbound and the .vcf/.md files in
//! your drive are still yours.
//!
//! VIP status lives on the contact: a contact is VIP when any of its email
//! addresses is on the VIP list (store_ext.rs), so marking a contact VIP
//! immediately affects how their mail is classified into Focused.

use anyhow::Result;
use chrono::{DateTime, Utc};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::store::Store;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Contact {
    pub id: String,
    pub name: String,
    pub emails: Vec<String>,
    pub phones: Vec<String>,
    #[serde(default)]
    pub org: Option<String>,
    #[serde(default)]
    pub notes: String,
    /// Group / list names this contact belongs to.
    #[serde(default)]
    pub groups: Vec<String>,
    /// Where the contact came from: "local" | "graph" | "google".
    pub source: String,
    #[serde(default)]
    pub remote_id: Option<String>,
    /// Free-form custom fields (key → value), exported to the Markdown file.
    #[serde(default)]
    pub custom: BTreeMap<String, String>,
    pub updated_at: DateTime<Utc>,
}

fn split(v: &str) -> Vec<String> {
    v.split('\u{1f}').filter(|s| !s.is_empty()).map(|s| s.to_string()).collect()
}
fn join(v: &[String]) -> String {
    v.join("\u{1f}")
}

impl Store {
    fn ensure_contacts(&self) -> Result<()> {
        self.conn.lock().unwrap().execute_batch(
            "CREATE TABLE IF NOT EXISTS contacts (
                id TEXT PRIMARY KEY, name TEXT NOT NULL, emails TEXT NOT NULL DEFAULT '',
                phones TEXT NOT NULL DEFAULT '', org TEXT, notes TEXT NOT NULL DEFAULT '',
                groups TEXT NOT NULL DEFAULT '', source TEXT NOT NULL DEFAULT 'local',
                remote_id TEXT, custom TEXT NOT NULL DEFAULT '{}', updated_at TEXT NOT NULL
            );",
        )?;
        Ok(())
    }

    fn row_contact(r: &rusqlite::Row) -> rusqlite::Result<Contact> {
        let emails: String = r.get(2)?;
        let phones: String = r.get(3)?;
        let groups: String = r.get(6)?;
        let custom: String = r.get(9)?;
        let updated: String = r.get(10)?;
        Ok(Contact {
            id: r.get(0)?,
            name: r.get(1)?,
            emails: split(&emails),
            phones: split(&phones),
            org: r.get(4)?,
            notes: r.get(5)?,
            groups: split(&groups),
            source: r.get(7)?,
            remote_id: r.get(8)?,
            custom: serde_json::from_str(&custom).unwrap_or_default(),
            updated_at: DateTime::parse_from_rfc3339(&updated)
                .map(|d| d.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now()),
        })
    }

    pub fn upsert_contact(&self, c: &Contact) -> Result<()> {
        self.ensure_contacts()?;
        self.conn.lock().unwrap().execute(
            "INSERT INTO contacts (id,name,emails,phones,org,notes,groups,source,remote_id,custom,updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)
             ON CONFLICT(id) DO UPDATE SET name=?2,emails=?3,phones=?4,org=?5,notes=?6,
             groups=?7,source=?8,remote_id=?9,custom=?10,updated_at=?11",
            params![
                c.id, c.name, join(&c.emails), join(&c.phones), c.org, c.notes,
                join(&c.groups), c.source, c.remote_id,
                serde_json::to_string(&c.custom)?, c.updated_at.to_rfc3339()
            ],
        )?;
        Ok(())
    }

    pub fn list_contacts(&self) -> Result<Vec<Contact>> {
        self.ensure_contacts()?;
        let conn = self.conn.lock().unwrap();
        let mut st = conn.prepare("SELECT * FROM contacts ORDER BY name COLLATE NOCASE")?;
        let rows = st.query_map([], Self::row_contact)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn search_contacts(&self, query: &str) -> Result<Vec<Contact>> {
        let q = format!("%{}%", query.to_lowercase());
        self.ensure_contacts()?;
        let conn = self.conn.lock().unwrap();
        let mut st = conn.prepare(
            "SELECT * FROM contacts WHERE lower(name) LIKE ?1 OR lower(emails) LIKE ?1
             OR lower(coalesce(org,'')) LIKE ?1 ORDER BY name COLLATE NOCASE",
        )?;
        let rows = st.query_map(params![q], Self::row_contact)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn get_contact(&self, id: &str) -> Result<Option<Contact>> {
        self.ensure_contacts()?;
        let conn = self.conn.lock().unwrap();
        let mut st = conn.prepare("SELECT * FROM contacts WHERE id=?1")?;
        let mut rows = st.query_map(params![id], Self::row_contact)?;
        Ok(rows.next().transpose()?)
    }

    pub fn find_contact_by_email(&self, email: &str) -> Result<Option<Contact>> {
        let email = email.to_lowercase();
        Ok(self
            .list_contacts()?
            .into_iter()
            .find(|c| c.emails.iter().any(|e| e.to_lowercase() == email)))
    }

    pub fn delete_contact(&self, id: &str) -> Result<bool> {
        self.ensure_contacts()?;
        Ok(self.conn.lock().unwrap().execute("DELETE FROM contacts WHERE id=?1", params![id])? > 0)
    }

    pub fn list_contact_groups(&self) -> Result<Vec<String>> {
        let mut groups: Vec<String> = Vec::new();
        for c in self.list_contacts()? {
            for g in c.groups {
                if !groups.contains(&g) {
                    groups.push(g);
                }
            }
        }
        groups.sort();
        Ok(groups)
    }

    /// Merge `drop_id` into `keep_id`: union of emails/phones/groups, notes
    /// concatenated, custom fields from keep win (drop fills gaps). Returns
    /// the merged contact. The dropped contact is deleted.
    pub fn merge_contacts(&self, keep_id: &str, drop_id: &str) -> Result<Option<Contact>> {
        let (Some(mut keep), Some(drop)) =
            (self.get_contact(keep_id)?, self.get_contact(drop_id)?)
        else {
            return Ok(None);
        };
        for e in drop.emails {
            if !keep.emails.contains(&e) {
                keep.emails.push(e);
            }
        }
        for p in drop.phones {
            if !keep.phones.contains(&p) {
                keep.phones.push(p);
            }
        }
        for g in drop.groups {
            if !keep.groups.contains(&g) {
                keep.groups.push(g);
            }
        }
        if keep.org.is_none() {
            keep.org = drop.org;
        }
        if !drop.notes.is_empty() {
            if !keep.notes.is_empty() {
                keep.notes.push_str("\n\n");
            }
            keep.notes.push_str(&drop.notes);
        }
        for (k, v) in drop.custom {
            keep.custom.entry(k).or_insert(v);
        }
        keep.updated_at = Utc::now();
        self.upsert_contact(&keep)?;
        self.delete_contact(drop_id)?;
        Ok(Some(keep))
    }

    /// VIP lives on the contact: true when any of its addresses is VIP.
    pub fn contact_is_vip(&self, c: &Contact) -> Result<bool> {
        for e in &c.emails {
            if self.is_vip(e)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Set/clear VIP for every address on the contact.
    pub fn set_contact_vip(&self, c: &Contact, vip: bool, added_by: &str) -> Result<()> {
        for e in &c.emails {
            if vip {
                self.add_vip(e, Some(c.name.clone()), added_by)?;
            } else {
                self.remove_vip(e)?;
            }
        }
        Ok(())
    }
}
