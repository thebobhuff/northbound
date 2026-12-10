//! Provider abstraction. Every mail/calendar backend (IMAP/SMTP, Microsoft
//! Graph, Google) implements these traits; the UI and MCP server only ever
//! talk to the local `Store` plus these traits — never to a vendor API directly.

use crate::model::*;
use anyhow::Result;
use async_trait::async_trait;

#[async_trait]
pub trait MailProvider: Send + Sync {
    fn account_id(&self) -> &str;
    async fn list_folders(&self) -> Result<Vec<Folder>>;
    /// Fetch up to `limit` most recent messages in `folder` (headers + bodies).
    async fn fetch_messages(&self, folder: &str, limit: u32) -> Result<Vec<Message>>;
    async fn send(&self, msg: &OutgoingMessage) -> Result<()>;
    async fn set_read(&self, remote_id: &str, folder: &str, read: bool) -> Result<()>;
    // ---- Folder management (server sync for the app's folder tree) ----
    // Default: unsupported. IMAP maps to CREATE/RENAME/DELETE; Graph maps to
    // the mailFolders API. Local store operations live in folders.rs and a
    // sync pass reconciles local <-> provider.
    async fn create_folder(&self, _name: &str) -> Result<()> {
        Err(anyhow::anyhow!("folder create not supported by this provider"))
    }
    async fn rename_folder(&self, _old: &str, _new: &str) -> Result<()> {
        Err(anyhow::anyhow!("folder rename not supported by this provider"))
    }
    async fn delete_folder(&self, _name: &str) -> Result<()> {
        Err(anyhow::anyhow!("folder delete not supported by this provider"))
    }
    async fn move_message(&self, _remote_id: &str, _from: &str, _to: &str) -> Result<()> {
        Err(anyhow::anyhow!("message move not supported by this provider"))
    }
}

/// Contacts sync. Providers that support two-way contacts (Microsoft Graph,
/// Google People) implement this; the local store remains a cache and the
/// user's drive (vCard/Markdown) remains the portable source of truth.
#[async_trait]
pub trait ContactsProvider: Send + Sync {
    fn account_id(&self) -> &str;
    async fn list_contacts(&self) -> Result<Vec<crate::contacts::Contact>>;
    async fn create_contact(&self, c: &crate::contacts::Contact) -> Result<String>; // returns remote id
    async fn update_contact(&self, c: &crate::contacts::Contact) -> Result<()>;
    async fn delete_contact(&self, remote_id: &str) -> Result<()>;
}

#[async_trait]
pub trait CalendarProvider: Send + Sync {
    fn account_id(&self) -> &str;
    async fn list_calendars(&self) -> Result<Vec<Calendar>>;
    async fn list_events(
        &self,
        calendar_id: &str,
        from: chrono::DateTime<chrono::Utc>,
        to: chrono::DateTime<chrono::Utc>,
    ) -> Result<Vec<CalendarEvent>>;
    async fn create_event(&self, ev: &NewEvent) -> Result<CalendarEvent>;
    async fn update_event(&self, ev: &CalendarEvent) -> Result<()>;
    async fn delete_event(&self, calendar_id: &str, event_id: &str) -> Result<()>;
    /// Accept / decline / tentative an invitation (free/busy is computed from
    /// `list_events` across calendars in the unified view).
    async fn respond(&self, calendar_id: &str, event_id: &str, response: ResponseStatus) -> Result<()>;
}
