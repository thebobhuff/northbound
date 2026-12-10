//! Store extensions: settings KV, Focused Inbox persistence, learned sender
//! history, VIP list, and the AI Draft Queue. Kept in one impl block file so
//! store.rs stays about mail/calendar CRUD.

use crate::focus::{Bucket, Classification};
use crate::model::*;
use crate::store::Store;
use anyhow::Result;
use chrono::Utc;
use rusqlite::params;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VipEntry {
    pub email: String,
    pub name: Option<String>,
    /// "user" or "agent:<client>" — agents may only add when the user asked.
    pub added_by: String,
}

fn draft_status_str(s: DraftStatus) -> &'static str {
    match s {
        DraftStatus::Pending => "pending",
        DraftStatus::Edited => "edited",
        DraftStatus::Approved => "approved",
        DraftStatus::Discarded => "discarded",
        DraftStatus::Sent => "sent",
    }
}
fn draft_status_parse(s: &str) -> DraftStatus {
    match s {
        "edited" => DraftStatus::Edited,
        "approved" => DraftStatus::Approved,
        "discarded" => DraftStatus::Discarded,
        "sent" => DraftStatus::Sent,
        _ => DraftStatus::Pending,
    }
}

impl Store {
    // ---- settings KV ----
    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT value FROM settings WHERE key=?1")?;
        let mut rows = stmt.query_map(params![key], |r| r.get::<_, String>(0))?;
        match rows.next() {
            Some(v) => Ok(Some(v?)),
            None => Ok(None),
        }
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value=?2",
            params![key, value],
        )?;
        Ok(())
    }

    // ---- focus persistence ----
    pub(crate) fn get_focus_row(&self, message_id: &str) -> Result<Option<Classification>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT bucket, reason, source FROM message_focus WHERE message_id=?1")?;
        let mut rows = stmt.query_map(params![message_id], |r| {
            Ok(Classification {
                bucket: Bucket::parse(&r.get::<_, String>(0)?),
                reason: r.get(1)?,
                source: r.get(2)?,
            })
        })?;
        match rows.next() {
            Some(v) => Ok(Some(v?)),
            None => Ok(None),
        }
    }

    pub(crate) fn set_focus_row(&self, message_id: &str, c: &Classification) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO message_focus (message_id, bucket, reason, source, updated_at) VALUES (?1,?2,?3,?4,?5)
             ON CONFLICT(message_id) DO UPDATE SET bucket=?2, reason=?3, source=?4, updated_at=?5",
            params![message_id, c.bucket.as_str(), c.reason, c.source, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    pub(crate) fn learned_counts(&self, sender_email: &str) -> Result<Option<(i64, i64)>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT focused_count, other_count FROM learned_senders WHERE sender=?1")?;
        let mut rows = stmt.query_map(params![sender_email], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
        })?;
        match rows.next() {
            Some(v) => Ok(Some(v?)),
            None => Ok(None),
        }
    }

    pub(crate) fn bump_learned(&self, sender_email: &str, bucket: Bucket) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let (f, o) = match bucket {
            Bucket::Focused => (1, 0),
            Bucket::Other => (0, 1),
        };
        conn.execute(
            "INSERT INTO learned_senders (sender, focused_count, other_count) VALUES (?1, ?2, ?3)
             ON CONFLICT(sender) DO UPDATE SET focused_count = focused_count + ?2, other_count = other_count + ?3",
            params![sender_email, f, o],
        )?;
        Ok(())
    }

    // ---- VIP list ----
    pub fn list_vips(&self) -> Result<Vec<VipEntry>> {
        Ok(self
            .get_setting("vip_list")?
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default())
    }

    pub fn is_vip(&self, email: &str) -> Result<bool> {
        let email = email.trim().to_lowercase();
        Ok(self.list_vips()?.iter().any(|v| v.email == email))
    }

    pub fn add_vip(&self, email: &str, name: Option<String>, added_by: &str) -> Result<VipEntry> {
        let entry = VipEntry {
            email: email.trim().to_lowercase(),
            name,
            added_by: added_by.to_string(),
        };
        let mut vips = self.list_vips()?;
        if let Some(existing) = vips.iter_mut().find(|v| v.email == entry.email) {
            *existing = entry.clone();
        } else {
            vips.push(entry.clone());
        }
        self.set_setting("vip_list", &serde_json::to_string(&vips)?)?;
        Ok(entry)
    }

    pub fn remove_vip(&self, email: &str) -> Result<bool> {
        let email = email.trim().to_lowercase();
        let mut vips = self.list_vips()?;
        let before = vips.len();
        vips.retain(|v| v.email != email);
        let changed = vips.len() != before;
        if changed {
            self.set_setting("vip_list", &serde_json::to_string(&vips)?)?;
        }
        Ok(changed)
    }

    // ---- AI Draft Queue ----
    fn row_to_draft(r: &rusqlite::Row) -> rusqlite::Result<Draft> {
        let parse = |s: String| {
            chrono::DateTime::parse_from_rfc3339(&s)
                .map(|d| d.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now())
        };
        Ok(Draft {
            id: r.get(0)?,
            account_id: r.get(1)?,
            reply_to_message_id: r.get(2)?,
            to: serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or_default(),
            cc: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default(),
            subject: r.get(5)?,
            body_text: r.get(6)?,
            body_html: r.get(7)?,
            status: draft_status_parse(&r.get::<_, String>(8)?),
            created_by: r.get(9)?,
            created_at: parse(r.get(10)?),
            updated_at: parse(r.get(11)?),
            version: r.get::<_, i64>(12)? as u32,
        })
    }

    const DRAFT_COLS: &'static str = "id, account_id, reply_to_id, recipients, cc, subject, body_text, body_html, status, created_by, created_at, updated_at, version";

    fn snapshot_version(&self, conn: &rusqlite::Connection, d: &Draft, edited_by: &str) -> Result<()> {
        conn.execute(
            "INSERT OR REPLACE INTO draft_versions (draft_id, version, subject, body_text, body_html, edited_by, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![d.id, d.version as i64, d.subject, d.body_text, d.body_html, edited_by, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    /// Create a draft (v1) with its first version snapshot.
    pub fn create_draft(&self, d: &Draft) -> Result<Draft> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO drafts (id, account_id, reply_to_id, recipients, cc, subject, body_text, body_html,
                                 status, created_by, created_at, updated_at, version)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
            params![
                d.id, d.account_id, d.reply_to_message_id,
                serde_json::to_string(&d.to)?, serde_json::to_string(&d.cc)?,
                d.subject, d.body_text, d.body_html, draft_status_str(d.status),
                d.created_by, d.created_at.to_rfc3339(), d.updated_at.to_rfc3339(),
                d.version as i64
            ],
        )?;
        self.snapshot_version(&conn, d, &format!("agent:{}", d.created_by))?;
        Ok(d.clone())
    }

    pub fn list_drafts(&self, status: Option<DraftStatus>) -> Result<Vec<Draft>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!(
            "SELECT {} FROM drafts ORDER BY updated_at DESC",
            Self::DRAFT_COLS
        ))?;
        let rows = stmt.query_map([], Self::row_to_draft)?;
        let all: Vec<Draft> = rows.collect::<std::result::Result<_, _>>()?;
        Ok(match status {
            Some(s) => all.into_iter().filter(|d| d.status == s).collect(),
            None => all,
        })
    }

    pub fn get_draft(&self, id: &str) -> Result<Option<Draft>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!("SELECT {} FROM drafts WHERE id=?1", Self::DRAFT_COLS))?;
        let mut rows = stmt.query_map(params![id], Self::row_to_draft)?;
        match rows.next() {
            Some(r) => Ok(Some(r?)),
            None => Ok(None),
        }
    }

    /// Apply an edit: bumps version, snapshots it, pending→edited.
    pub fn update_draft(
        &self,
        id: &str,
        to: Option<Vec<String>>,
        subject: Option<String>,
        body_text: Option<String>,
        body_html: Option<Option<String>>,
        edited_by: &str,
    ) -> Result<Option<Draft>> {
        let Some(mut d) = self.get_draft(id)? else { return Ok(None) };
        if let Some(v) = to {
            d.to = v;
        }
        if let Some(v) = subject {
            d.subject = v;
        }
        if let Some(v) = body_text {
            d.body_text = v;
        }
        if let Some(v) = body_html {
            d.body_html = v;
        }
        d.version += 1;
        d.updated_at = Utc::now();
        if d.status == DraftStatus::Pending {
            d.status = DraftStatus::Edited;
        }
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE drafts SET recipients=?2, subject=?3, body_text=?4, body_html=?5, status=?6, updated_at=?7, version=?8 WHERE id=?1",
            params![
                d.id, serde_json::to_string(&d.to)?, d.subject, d.body_text, d.body_html,
                draft_status_str(d.status), d.updated_at.to_rfc3339(), d.version as i64
            ],
        )?;
        self.snapshot_version(&conn, &d, edited_by)?;
        Ok(Some(d))
    }

    pub fn set_draft_status(&self, id: &str, status: DraftStatus) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let n = conn.execute(
            "UPDATE drafts SET status=?2, updated_at=?3 WHERE id=?1",
            params![id, draft_status_str(status), Utc::now().to_rfc3339()],
        )?;
        Ok(n > 0)
    }

    pub fn draft_versions(&self, draft_id: &str) -> Result<Vec<DraftVersion>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT draft_id, version, subject, body_text, body_html, edited_by, created_at
             FROM draft_versions WHERE draft_id=?1 ORDER BY version ASC",
        )?;
        let rows = stmt.query_map(params![draft_id], |r| {
            let created: String = r.get(6)?;
            Ok(DraftVersion {
                draft_id: r.get(0)?,
                version: r.get::<_, i64>(1)? as u32,
                subject: r.get(2)?,
                body_text: r.get(3)?,
                body_html: r.get(4)?,
                edited_by: r.get(5)?,
                created_at: chrono::DateTime::parse_from_rfc3339(&created)
                    .map(|d| d.with_timezone(&Utc))
                    .unwrap_or_else(|_| Utc::now()),
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn count_drafts(&self, status: Option<DraftStatus>) -> Result<usize> {
        Ok(self.list_drafts(status)?.len())
    }
}
