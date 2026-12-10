//! SQLite local store (rusqlite, bundled SQLite). This is the single source of
//! truth the UI and the MCP server both read/write; providers sync into it.

use crate::model::*;
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection};
use std::path::Path;
use std::sync::Mutex;

pub struct Store {
    pub(crate) conn: Mutex<Connection>,
}

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS accounts (
    id TEXT PRIMARY KEY, display_name TEXT NOT NULL, email TEXT NOT NULL, kind TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS folders (
    account_id TEXT NOT NULL, name TEXT NOT NULL, total INTEGER NOT NULL DEFAULT 0,
    unread INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (account_id, name)
);
CREATE TABLE IF NOT EXISTS messages (
    id TEXT PRIMARY KEY, account_id TEXT NOT NULL, folder TEXT NOT NULL,
    remote_id TEXT, sender TEXT NOT NULL, recipients TEXT NOT NULL,
    subject TEXT NOT NULL, date TEXT NOT NULL, body_text TEXT NOT NULL,
    body_html TEXT, is_read INTEGER NOT NULL DEFAULT 0,
    is_flagged INTEGER NOT NULL DEFAULT 0, has_attachments INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS calendars (
    id TEXT PRIMARY KEY, account_id TEXT NOT NULL, name TEXT NOT NULL,
    source TEXT NOT NULL, color TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS events (
    id TEXT PRIMARY KEY, calendar_id TEXT NOT NULL, title TEXT NOT NULL,
    start TEXT NOT NULL, end TEXT NOT NULL, all_day INTEGER NOT NULL DEFAULT 0,
    location TEXT, description TEXT, organizer TEXT, attendees TEXT NOT NULL,
    my_response TEXT NOT NULL, teams_join_url TEXT, is_online INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY, value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS message_focus (
    message_id TEXT PRIMARY KEY, bucket TEXT NOT NULL, reason TEXT NOT NULL,
    source TEXT NOT NULL, updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS learned_senders (
    sender TEXT PRIMARY KEY, focused_count INTEGER NOT NULL DEFAULT 0,
    other_count INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS drafts (
    id TEXT PRIMARY KEY, account_id TEXT NOT NULL, reply_to_id TEXT,
    recipients TEXT NOT NULL, cc TEXT NOT NULL, subject TEXT NOT NULL,
    body_text TEXT NOT NULL, body_html TEXT, status TEXT NOT NULL,
    created_by TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
    version INTEGER NOT NULL DEFAULT 1
);
CREATE TABLE IF NOT EXISTS draft_versions (
    draft_id TEXT NOT NULL, version INTEGER NOT NULL, subject TEXT NOT NULL,
    body_text TEXT NOT NULL, body_html TEXT, edited_by TEXT NOT NULL,
    created_at TEXT NOT NULL, PRIMARY KEY (draft_id, version)
);
"#;

fn kind_str(k: AccountKind) -> &'static str {
    match k {
        AccountKind::Imap => "imap",
        AccountKind::Microsoft365 => "microsoft365",
        AccountKind::Google => "google",
        AccountKind::Demo => "demo",
    }
}
fn kind_parse(s: &str) -> AccountKind {
    match s {
        "imap" => AccountKind::Imap,
        "microsoft365" => AccountKind::Microsoft365,
        "google" => AccountKind::Google,
        _ => AccountKind::Demo,
    }
}
fn source_str(s: CalendarSource) -> &'static str {
    match s {
        CalendarSource::Google => "google",
        CalendarSource::Microsoft365 => "microsoft365",
        CalendarSource::Local => "local",
    }
}
fn source_parse(s: &str) -> CalendarSource {
    match s {
        "google" => CalendarSource::Google,
        "microsoft365" => CalendarSource::Microsoft365,
        _ => CalendarSource::Local,
    }
}
fn resp_str(r: ResponseStatus) -> &'static str {
    match r {
        ResponseStatus::Accepted => "accepted",
        ResponseStatus::Declined => "declined",
        ResponseStatus::Tentative => "tentative",
        ResponseStatus::NeedsAction => "needs_action",
        ResponseStatus::Organizer => "organizer",
    }
}
pub fn resp_parse(s: &str) -> ResponseStatus {
    match s {
        "accepted" => ResponseStatus::Accepted,
        "declined" => ResponseStatus::Declined,
        "tentative" => ResponseStatus::Tentative,
        "organizer" => ResponseStatus::Organizer,
        _ => ResponseStatus::NeedsAction,
    }
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path).with_context(|| format!("open store {path:?}"))?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn: Mutex::new(conn) })
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn: Mutex::new(conn) })
    }

    pub fn is_empty(&self) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM accounts", [], |r| r.get(0))?;
        Ok(n == 0)
    }

    // ---- accounts & folders ----

    pub fn upsert_account(&self, a: &Account) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO accounts (id, display_name, email, kind) VALUES (?1,?2,?3,?4)
             ON CONFLICT(id) DO UPDATE SET display_name=?2, email=?3, kind=?4",
            params![a.id, a.display_name, a.email, kind_str(a.kind)],
        )?;
        Ok(())
    }

    pub fn list_accounts(&self) -> Result<Vec<Account>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT id, display_name, email, kind FROM accounts ORDER BY display_name")?;
        let rows = stmt.query_map([], |r| {
            Ok(Account {
                id: r.get(0)?,
                display_name: r.get(1)?,
                email: r.get(2)?,
                kind: kind_parse(&r.get::<_, String>(3)?),
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn upsert_folder(&self, f: &Folder) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO folders (account_id, name, total, unread) VALUES (?1,?2,?3,?4)
             ON CONFLICT(account_id, name) DO UPDATE SET total=?3, unread=?4",
            params![f.account_id, f.name, f.total, f.unread],
        )?;
        Ok(())
    }

    pub fn list_folders(&self, account_id: &str) -> Result<Vec<Folder>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT account_id, name, total, unread FROM folders WHERE account_id=?1 ORDER BY name",
        )?;
        let rows = stmt.query_map(params![account_id], |r| {
            Ok(Folder { account_id: r.get(0)?, name: r.get(1)?, total: r.get(2)?, unread: r.get(3)? })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// All folders across accounts ("list_mailboxes" in MCP terms).
    pub fn list_all_folders(&self) -> Result<Vec<Folder>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT account_id, name, total, unread FROM folders ORDER BY account_id, name")?;
        let rows = stmt.query_map([], |r| {
            Ok(Folder { account_id: r.get(0)?, name: r.get(1)?, total: r.get(2)?, unread: r.get(3)? })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    // ---- messages ----

    pub fn upsert_message(&self, m: &Message) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO messages (id, account_id, folder, remote_id, sender, recipients, subject, date,
                                   body_text, body_html, is_read, is_flagged, has_attachments)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)
             ON CONFLICT(id) DO UPDATE SET folder=?3, subject=?7, body_text=?9, body_html=?10,
                                           is_read=?11, is_flagged=?12",
            params![
                m.id, m.account_id, m.folder, m.remote_id, m.sender,
                serde_json::to_string(&m.recipients)?, m.subject,
                m.date.to_rfc3339(), m.body_text, m.body_html,
                m.is_read as i64, m.is_flagged as i64, m.has_attachments as i64
            ],
        )?;
        Ok(())
    }

    fn row_to_message(r: &rusqlite::Row) -> rusqlite::Result<Message> {
        let recipients: String = r.get(5)?;
        let date: String = r.get(7)?;
        Ok(Message {
            id: r.get(0)?,
            account_id: r.get(1)?,
            folder: r.get(2)?,
            remote_id: r.get(3)?,
            sender: r.get(4)?,
            recipients: serde_json::from_str(&recipients).unwrap_or_default(),
            subject: r.get(6)?,
            date: DateTime::parse_from_rfc3339(&date)
                .map(|d| d.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now()),
            body_text: r.get(8)?,
            body_html: r.get(9)?,
            is_read: r.get::<_, i64>(10)? != 0,
            is_flagged: r.get::<_, i64>(11)? != 0,
            has_attachments: r.get::<_, i64>(12)? != 0,
        })
    }

    const MSG_COLS: &'static str = "id, account_id, folder, remote_id, sender, recipients, subject, date, body_text, body_html, is_read, is_flagged, has_attachments";

    pub fn list_messages(&self, account_id: &str, folder: &str, limit: u32) -> Result<Vec<Message>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!(
            "SELECT {} FROM messages WHERE account_id=?1 AND folder=?2 ORDER BY date DESC LIMIT ?3",
            Self::MSG_COLS
        ))?;
        let rows = stmt.query_map(params![account_id, folder, limit], Self::row_to_message)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn search_messages(&self, query: &str, limit: u32) -> Result<Vec<Message>> {
        let like = format!("%{query}%");
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!(
            "SELECT {} FROM messages WHERE subject LIKE ?1 OR sender LIKE ?1 OR body_text LIKE ?1 ORDER BY date DESC LIMIT ?2",
            Self::MSG_COLS
        ))?;
        let rows = stmt.query_map(params![like, limit], Self::row_to_message)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn get_message(&self, id: &str) -> Result<Option<Message>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!("SELECT {} FROM messages WHERE id=?1", Self::MSG_COLS))?;
        let mut rows = stmt.query_map(params![id], Self::row_to_message)?;
        match rows.next() {
            Some(r) => Ok(Some(r?)),
            None => Ok(None),
        }
    }

    pub fn set_message_read(&self, id: &str, read: bool) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let n = conn.execute("UPDATE messages SET is_read=?2 WHERE id=?1", params![id, read as i64])?;
        Ok(n > 0)
    }

    pub fn set_message_flagged(&self, id: &str, flagged: bool) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let n = conn.execute("UPDATE messages SET is_flagged=?2 WHERE id=?1", params![id, flagged as i64])?;
        Ok(n > 0)
    }

    // ---- calendars & events ----

    pub fn upsert_calendar(&self, c: &Calendar) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO calendars (id, account_id, name, source, color) VALUES (?1,?2,?3,?4,?5)
             ON CONFLICT(id) DO UPDATE SET name=?3, source=?4, color=?5",
            params![c.id, c.account_id, c.name, source_str(c.source), c.color],
        )?;
        Ok(())
    }

    pub fn list_calendars(&self) -> Result<Vec<Calendar>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT id, account_id, name, source, color FROM calendars ORDER BY name")?;
        let rows = stmt.query_map([], |r| {
            Ok(Calendar {
                id: r.get(0)?,
                account_id: r.get(1)?,
                name: r.get(2)?,
                source: source_parse(&r.get::<_, String>(3)?),
                color: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn upsert_event(&self, e: &CalendarEvent) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO events (id, calendar_id, title, start, end, all_day, location, description,
                                 organizer, attendees, my_response, teams_join_url, is_online)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)
             ON CONFLICT(id) DO UPDATE SET title=?3, start=?4, end=?5, location=?7, description=?8,
                                           attendees=?10, my_response=?11, teams_join_url=?12, is_online=?13",
            params![
                e.id, e.calendar_id, e.title, e.start.to_rfc3339(), e.end.to_rfc3339(),
                e.all_day as i64, e.location, e.description, e.organizer,
                serde_json::to_string(&e.attendees)?, resp_str(e.my_response),
                e.teams_join_url, e.is_online_meeting as i64
            ],
        )?;
        Ok(())
    }

    fn row_to_event(r: &rusqlite::Row) -> rusqlite::Result<CalendarEvent> {
        let parse = |s: String| {
            DateTime::parse_from_rfc3339(&s)
                .map(|d| d.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now())
        };
        let attendees: String = r.get(9)?;
        Ok(CalendarEvent {
            id: r.get(0)?,
            calendar_id: r.get(1)?,
            title: r.get(2)?,
            start: parse(r.get(3)?),
            end: parse(r.get(4)?),
            all_day: r.get::<_, i64>(5)? != 0,
            location: r.get(6)?,
            description: r.get(7)?,
            organizer: r.get(8)?,
            attendees: serde_json::from_str(&attendees).unwrap_or_default(),
            my_response: resp_parse(&r.get::<_, String>(10)?),
            teams_join_url: r.get(11)?,
            is_online_meeting: r.get::<_, i64>(12)? != 0,
        })
    }

    const EVT_COLS: &'static str = "id, calendar_id, title, start, end, all_day, location, description, organizer, attendees, my_response, teams_join_url, is_online";

    /// Unified view: events from every calendar overlapping [from, to).
    pub fn list_events(&self, from: DateTime<Utc>, to: DateTime<Utc>) -> Result<Vec<CalendarEvent>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!(
            "SELECT {} FROM events WHERE start < ?2 AND end > ?1 ORDER BY start ASC",
            Self::EVT_COLS
        ))?;
        let rows = stmt.query_map(params![from.to_rfc3339(), to.to_rfc3339()], Self::row_to_event)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn get_event(&self, id: &str) -> Result<Option<CalendarEvent>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!("SELECT {} FROM events WHERE id=?1", Self::EVT_COLS))?;
        let mut rows = stmt.query_map(params![id], Self::row_to_event)?;
        match rows.next() {
            Some(r) => Ok(Some(r?)),
            None => Ok(None),
        }
    }

    pub fn delete_event(&self, id: &str) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let n = conn.execute("DELETE FROM events WHERE id=?1", params![id])?;
        Ok(n > 0)
    }

    pub fn set_event_response(&self, id: &str, response: ResponseStatus) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let n = conn.execute(
            "UPDATE events SET my_response=?2 WHERE id=?1",
            params![id, resp_str(response)],
        )?;
        Ok(n > 0)
    }
}
