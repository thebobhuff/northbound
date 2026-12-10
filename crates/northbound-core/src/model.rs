//! Core data model: accounts, folders, messages, calendars, events.
//! Provider-agnostic: IMAP, Microsoft Graph and Google data all map into these types.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountKind {
    Imap,
    Microsoft365,
    Google,
    Demo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Account {
    pub id: String,
    pub display_name: String,
    pub email: String,
    pub kind: AccountKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Folder {
    pub account_id: String,
    pub name: String,
    pub total: u32,
    pub unread: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub account_id: String,
    pub folder: String,
    /// IMAP UID or provider id, when known.
    pub remote_id: Option<String>,
    pub sender: String,
    pub recipients: Vec<String>,
    pub subject: String,
    pub date: DateTime<Utc>,
    pub body_text: String,
    /// Sanitized-at-render-time HTML body, when the message has one.
    pub body_html: Option<String>,
    pub is_read: bool,
    pub is_flagged: bool,
    pub has_attachments: bool,
}

impl Message {
    pub fn snippet(&self, max: usize) -> String {
        let flat: String = self.body_text.split_whitespace().collect::<Vec<_>>().join(" ");
        if flat.chars().count() <= max {
            flat
        } else {
            flat.chars().take(max).collect::<String>() + "…"
        }
    }
}

/// A message to send. `body_html` set means a multipart (text + HTML) message.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutgoingMessage {
    pub from_account: String,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub subject: String,
    pub body_text: String,
    pub body_html: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CalendarSource {
    Google,
    Microsoft365,
    Local,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Calendar {
    pub id: String,
    pub account_id: String,
    pub name: String,
    pub source: CalendarSource,
    /// Hex color used in the unified view, e.g. "#4f7cff".
    pub color: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResponseStatus {
    Accepted,
    Declined,
    Tentative,
    NeedsAction,
    Organizer,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Attendee {
    pub email: String,
    pub name: Option<String>,
    pub response: ResponseStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalendarEvent {
    pub id: String,
    pub calendar_id: String,
    pub title: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub all_day: bool,
    pub location: Option<String>,
    pub description: Option<String>,
    pub organizer: Option<String>,
    pub attendees: Vec<Attendee>,
    /// The signed-in user's own response to this event.
    pub my_response: ResponseStatus,
    /// Microsoft Teams join URL. Teams meetings are a property of M365 calendar
    /// events (Graph `onlineMeeting`), not a separate Teams API.
    pub teams_join_url: Option<String>,
    pub is_online_meeting: bool,
}

/// AI Draft Queue item. Drafts are written by AI agents (via MCP) or the user,
/// reviewed/edited in the desktop UI, and — by hard rule — can only reach
/// `Sent` from the desktop app, after the user's explicit approval there.
/// MCP has no tool that sends a draft.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DraftStatus {
    Pending,
    Edited,
    /// An agent marked it ready; this is NOT send approval (see above).
    Approved,
    Discarded,
    Sent,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Draft {
    pub id: String,
    pub account_id: String,
    pub reply_to_message_id: Option<String>,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub subject: String,
    pub body_text: String,
    pub body_html: Option<String>,
    pub status: DraftStatus,
    /// Which agent/client wrote it, e.g. "claude-desktop", "mcp-inspector", "user".
    pub created_by: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub version: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DraftVersion {
    pub draft_id: String,
    pub version: u32,
    pub subject: String,
    pub body_text: String,
    pub body_html: Option<String>,
    /// "agent:<client>" or "user".
    pub edited_by: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewEvent {
    pub calendar_id: String,
    pub title: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub location: Option<String>,
    pub description: Option<String>,
    pub invitees: Vec<String>,
    /// When true and the calendar is M365, create as a Teams online meeting
    /// (Graph: isOnlineMeeting=true, onlineMeetingProvider=teamsForBusiness).
    pub make_teams_meeting: bool,
}
