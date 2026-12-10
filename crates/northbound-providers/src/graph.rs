//! Microsoft 365 via Microsoft Graph REST.
//!
//! Auth: OAuth2 device-code flow (no embedded secrets; the user signs in with
//! their own account against their own Azure app registration). Tokens are
//! cached in a local JSON file.
//!
//! Teams meetings: created and joined through Graph calendar events —
//! `isOnlineMeeting: true, onlineMeetingProvider: "teamsForBusiness"` on event
//! create, and the returned `onlineMeeting.joinUrl`. There is deliberately no
//! separate Teams API integration; Teams meetings are a property of M365
//! calendar events (see README).

use crate::config::GraphConfig;
use anyhow::{anyhow, Context, Result};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use northbound_core::model::*;
use northbound_core::{CalendarProvider, MailProvider};
use serde::Deserialize;
use std::path::Path;

const GRAPH: &str = "https://graph.microsoft.com/v1.0";
const SCOPES: &str = "openid profile offline_access Mail.ReadWrite Mail.Send Calendars.ReadWrite";

#[derive(Debug, Clone, serde::Serialize, Deserialize)]
pub struct TokenSet {
    pub access_token: String,
    pub refresh_token: Option<String>,
    /// Unix seconds when the access token expires.
    pub expires_at: i64,
}

#[derive(Debug, Deserialize)]
pub struct DeviceCodeResponse {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
    pub message: String,
}

/// Step 1 of the device-code flow: returns the code the user enters at
/// `verification_uri`. Step 2 (`poll_for_token`) completes sign-in.
pub async fn request_device_code(cfg: &GraphConfig) -> Result<DeviceCodeResponse> {
    let http = reqwest::Client::new();
    let resp = http
        .post(format!(
            "https://login.microsoftonline.com/{}/oauth2/v2.0/devicecode",
            cfg.tenant
        ))
        .form(&[("client_id", cfg.client_id.as_str()), ("scope", SCOPES)])
        .send()
        .await?;
    if !resp.status().is_success() {
        return Err(anyhow!("device code request failed: {}", resp.text().await?));
    }
    Ok(resp.json().await?)
}

/// Step 2: poll until the user completes sign-in (or the code expires).
pub async fn poll_for_token(cfg: &GraphConfig, dc: &DeviceCodeResponse) -> Result<TokenSet> {
    let http = reqwest::Client::new();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(dc.expires_in);
    loop {
        if std::time::Instant::now() > deadline {
            return Err(anyhow!("device code expired before sign-in completed"));
        }
        tokio::time::sleep(std::time::Duration::from_secs(dc.interval.max(2))).await;
        let resp = http
            .post(format!(
                "https://login.microsoftonline.com/{}/oauth2/v2.0/token",
                cfg.tenant
            ))
            .form(&[
                ("client_id", cfg.client_id.as_str()),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ("device_code", dc.device_code.as_str()),
            ])
            .send()
            .await?;
        let body: serde_json::Value = resp.json().await?;
        if let Some(tok) = body.get("access_token").and_then(|v| v.as_str()) {
            let set = TokenSet {
                access_token: tok.to_string(),
                refresh_token: body.get("refresh_token").and_then(|v| v.as_str()).map(|s| s.to_string()),
                expires_at: Utc::now().timestamp() + body.get("expires_in").and_then(|v| v.as_i64()).unwrap_or(3600),
            };
            save_tokens(cfg, &set)?;
            return Ok(set);
        }
        match body.get("error").and_then(|v| v.as_str()) {
            Some("authorization_pending") | Some("slow_down") => continue,
            other => return Err(anyhow!("token poll failed: {other:?}")),
        }
    }
}

fn save_tokens(cfg: &GraphConfig, set: &TokenSet) -> Result<()> {
    let path = Path::new(&cfg.token_cache_path);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, serde_json::to_string(set)?)?;
    Ok(())
}

pub fn load_tokens(cfg: &GraphConfig) -> Result<TokenSet> {
    let raw = std::fs::read_to_string(&cfg.token_cache_path)
        .context("no Graph token cache — run the device-code sign-in first")?;
    Ok(serde_json::from_str(&raw)?)
}

pub struct GraphProvider {
    cfg: GraphConfig,
    http: reqwest::Client,
}

impl GraphProvider {
    pub fn new(cfg: GraphConfig) -> Self {
        Self { cfg, http: reqwest::Client::new() }
    }

    async fn token(&self) -> Result<String> {
        let set = load_tokens(&self.cfg)?;
        if set.expires_at < Utc::now().timestamp() + 60 {
            return Err(anyhow!("Graph access token expired — sign in again (refresh flow is on the roadmap)"));
        }
        Ok(set.access_token)
    }

    async fn get(&self, path: &str) -> Result<serde_json::Value> {
        let resp = self
            .http
            .get(format!("{GRAPH}{path}"))
            .bearer_auth(self.token().await?)
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(anyhow!("Graph GET {path}: {}", resp.text().await?));
        }
        Ok(resp.json().await?)
    }

    async fn post(&self, path: &str, body: serde_json::Value) -> Result<serde_json::Value> {
        let resp = self
            .http
            .post(format!("{GRAPH}{path}"))
            .bearer_auth(self.token().await?)
            .json(&body)
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(anyhow!("Graph POST {path}: {}", resp.text().await?));
        }
        let text = resp.text().await?;
        if text.is_empty() {
            return Ok(serde_json::json!({}));
        }
        Ok(serde_json::from_str(&text)?)
    }

    async fn delete(&self, path: &str) -> Result<()> {
        let resp = self
            .http
            .delete(format!("{GRAPH}{path}"))
            .bearer_auth(self.token().await?)
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(anyhow!("Graph DELETE {path}: {}", resp.text().await?));
        }
        Ok(())
    }
}

fn graph_message(v: &serde_json::Value, account_id: &str, folder: &str) -> Message {
    let get = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_string();
    let addr = |k: &str| {
        v.get(k)
            .and_then(|x| x.get("emailAddress"))
            .and_then(|x| x.get("address"))
            .and_then(|x| x.as_str())
            .unwrap_or_default()
            .to_string()
    };
    let recipients = v
        .get("toRecipients")
        .and_then(|x| x.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|r| r.get("emailAddress")?.get("address")?.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let body = v.get("body");
    let content_type = body.and_then(|b| b.get("contentType")).and_then(|x| x.as_str()).unwrap_or("text");
    let content = body.and_then(|b| b.get("content")).and_then(|x| x.as_str()).unwrap_or_default();
    let (body_text, body_html) = if content_type.eq_ignore_ascii_case("html") {
        (northbound_core::html::html_to_text(content), Some(content.to_string()))
    } else {
        (content.to_string(), None)
    };
    Message {
        id: format!("{account_id}:{}", get("id")),
        account_id: account_id.to_string(),
        folder: folder.to_string(),
        remote_id: Some(get("id")),
        sender: addr("from"),
        recipients,
        subject: get("subject"),
        date: DateTime::parse_from_rfc3339(&get("receivedDateTime"))
            .map(|d| d.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now()),
        body_text,
        body_html,
        is_read: v.get("isRead").and_then(|x| x.as_bool()).unwrap_or(false),
        is_flagged: v
            .get("flag")
            .and_then(|f| f.get("flagStatus"))
            .and_then(|x| x.as_str())
            == Some("flagged"),
        has_attachments: v.get("hasAttachments").and_then(|x| x.as_bool()).unwrap_or(false),
    }
}

fn graph_event(v: &serde_json::Value, account_id: &str, calendar_id: &str) -> CalendarEvent {
    let get = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_string();
    let when = |k: &str| {
        v.get(k)
            .and_then(|x| x.get("dateTime"))
            .and_then(|x| x.as_str())
            .and_then(|s| chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f").ok())
            .map(|n| DateTime::from_naive_utc_and_offset(n, Utc))
            .unwrap_or_else(Utc::now)
    };
    let attendees = v
        .get("attendees")
        .and_then(|x| x.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|a| {
                    let email = a.get("emailAddress")?.get("address")?.as_str()?.to_string();
                    let response = match a.get("status")?.get("response")?.as_str()? {
                        "accepted" => ResponseStatus::Accepted,
                        "declined" => ResponseStatus::Declined,
                        "tentativelyAccepted" => ResponseStatus::Tentative,
                        "organizer" => ResponseStatus::Organizer,
                        _ => ResponseStatus::NeedsAction,
                    };
                    Some(Attendee { email, name: None, response })
                })
                .collect()
        })
        .unwrap_or_default();
    let my_response = match v.get("responseStatus").and_then(|r| r.get("response")).and_then(|x| x.as_str()) {
        Some("accepted") => ResponseStatus::Accepted,
        Some("declined") => ResponseStatus::Declined,
        Some("tentativelyAccepted") => ResponseStatus::Tentative,
        Some("organizer") => ResponseStatus::Organizer,
        _ => ResponseStatus::NeedsAction,
    };
    let teams_join_url = v
        .get("onlineMeeting")
        .and_then(|o| o.get("joinUrl"))
        .and_then(|x| x.as_str())
        .map(|s| s.to_string());
    CalendarEvent {
        id: format!("{account_id}:{}", get("id")),
        calendar_id: calendar_id.to_string(),
        title: get("subject"),
        start: when("start"),
        end: when("end"),
        all_day: v.get("isAllDay").and_then(|x| x.as_bool()).unwrap_or(false),
        location: v.get("location").and_then(|l| l.get("displayName")).and_then(|x| x.as_str()).map(|s| s.to_string()),
        description: v.get("bodyPreview").and_then(|x| x.as_str()).map(|s| s.to_string()),
        organizer: v
            .get("organizer")
            .and_then(|o| o.get("emailAddress"))
            .and_then(|e| e.get("address"))
            .and_then(|x| x.as_str())
            .map(|s| s.to_string()),
        attendees,
        my_response,
        teams_join_url: teams_join_url.clone(),
        is_online_meeting: teams_join_url.is_some()
            || v.get("isOnlineMeeting").and_then(|x| x.as_bool()).unwrap_or(false),
    }
}

fn event_body(ev: &NewEvent, tz: &str) -> serde_json::Value {
    let mut body = serde_json::json!({
        "subject": ev.title,
        "start": { "dateTime": ev.start.format("%Y-%m-%dT%H:%M:%S").to_string(), "timeZone": tz },
        "end": { "dateTime": ev.end.format("%Y-%m-%dT%H:%M:%S").to_string(), "timeZone": tz },
        "attendees": ev.invitees.iter().map(|e| serde_json::json!({
            "emailAddress": { "address": e }, "type": "required"
        })).collect::<Vec<_>>(),
    });
    if let Some(loc) = &ev.location {
        body["location"] = serde_json::json!({ "displayName": loc });
    }
    if let Some(desc) = &ev.description {
        body["body"] = serde_json::json!({ "contentType": "text", "content": desc });
    }
    if ev.make_teams_meeting {
        // Teams meeting = an online meeting ON the calendar event (Graph onlineMeetings model).
        body["isOnlineMeeting"] = serde_json::json!(true);
        body["onlineMeetingProvider"] = serde_json::json!("teamsForBusiness");
    }
    body
}

#[async_trait]
impl MailProvider for GraphProvider {
    fn account_id(&self) -> &str {
        &self.cfg.account_id
    }

    async fn list_folders(&self) -> Result<Vec<Folder>> {
        let v = self.get("/me/mailFolders?$top=50").await?;
        let mut out = Vec::new();
        if let Some(arr) = v.get("value").and_then(|x| x.as_array()) {
            for f in arr {
                out.push(Folder {
                    account_id: self.cfg.account_id.clone(),
                    name: f.get("displayName").and_then(|x| x.as_str()).unwrap_or_default().to_string(),
                    total: f.get("totalItemCount").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
                    unread: f.get("unreadItemCount").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
                });
            }
        }
        Ok(out)
    }

    async fn fetch_messages(&self, folder: &str, limit: u32) -> Result<Vec<Message>> {
        // Graph addresses well-known folders by name (inbox, sentitems, …).
        let path = format!(
            "/me/mailFolders/{folder}/messages?$top={limit}&$orderby=receivedDateTime%20desc&$select=id,subject,from,toRecipients,receivedDateTime,isRead,flag,hasAttachments,body"
        );
        let v = self.get(&path).await?;
        let mut out = Vec::new();
        if let Some(arr) = v.get("value").and_then(|x| x.as_array()) {
            for m in arr {
                out.push(graph_message(m, &self.cfg.account_id, folder));
            }
        }
        Ok(out)
    }

    async fn send(&self, msg: &OutgoingMessage) -> Result<()> {
        let to: Vec<serde_json::Value> = msg
            .to
            .iter()
            .map(|e| serde_json::json!({ "emailAddress": { "address": e } }))
            .collect();
        let (content_type, content) = match &msg.body_html {
            Some(html) => ("html", html.clone()),
            None => ("text", msg.body_text.clone()),
        };
        self.post(
            "/me/sendMail",
            serde_json::json!({
                "message": {
                    "subject": msg.subject,
                    "body": { "contentType": content_type, "content": content },
                    "toRecipients": to
                },
                "saveToSentItems": true
            }),
        )
        .await?;
        Ok(())
    }

    async fn set_read(&self, remote_id: &str, _folder: &str, read: bool) -> Result<()> {
        let resp = self
            .http
            .patch(format!("{GRAPH}/me/messages/{remote_id}"))
            .bearer_auth(self.token().await?)
            .json(&serde_json::json!({ "isRead": read }))
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(anyhow!("Graph PATCH message: {}", resp.text().await?));
        }
        Ok(())
    }
}

#[async_trait]
impl CalendarProvider for GraphProvider {
    fn account_id(&self) -> &str {
        &self.cfg.account_id
    }

    async fn list_calendars(&self) -> Result<Vec<Calendar>> {
        let v = self.get("/me/calendars?$top=50").await?;
        let mut out = Vec::new();
        if let Some(arr) = v.get("value").and_then(|x| x.as_array()) {
            for c in arr {
                let id = c.get("id").and_then(|x| x.as_str()).unwrap_or_default();
                out.push(Calendar {
                    id: format!("{}:{id}", self.cfg.account_id),
                    account_id: self.cfg.account_id.clone(),
                    name: c.get("name").and_then(|x| x.as_str()).unwrap_or_default().to_string(),
                    source: CalendarSource::Microsoft365,
                    color: "#4f7cff".to_string(),
                });
            }
        }
        Ok(out)
    }

    async fn list_events(
        &self,
        calendar_id: &str,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
    ) -> Result<Vec<CalendarEvent>> {
        let remote = calendar_id.split(':').skip(1).collect::<Vec<_>>().join(":");
        let path = format!(
            "/me/calendars/{remote}/calendarView?startDateTime={}&endDateTime={}&$top=100",
            urlencoding::encode(&from.to_rfc3339()),
            urlencoding::encode(&to.to_rfc3339())
        );
        let v = self.get(&path).await?;
        let mut out = Vec::new();
        if let Some(arr) = v.get("value").and_then(|x| x.as_array()) {
            for e in arr {
                out.push(graph_event(e, &self.cfg.account_id, calendar_id));
            }
        }
        Ok(out)
    }

    async fn create_event(&self, ev: &NewEvent) -> Result<CalendarEvent> {
        let remote = ev.calendar_id.split(':').skip(1).collect::<Vec<_>>().join(":");
        let v = self
            .post(&format!("/me/calendars/{remote}/events"), event_body(ev, "UTC"))
            .await?;
        Ok(graph_event(&v, &self.cfg.account_id, &ev.calendar_id))
    }

    async fn update_event(&self, ev: &CalendarEvent) -> Result<()> {
        let remote = ev.id.split(':').skip(1).collect::<Vec<_>>().join(":");
        let resp = self
            .http
            .patch(format!("{GRAPH}/me/events/{remote}"))
            .bearer_auth(self.token().await?)
            .json(&serde_json::json!({ "subject": ev.title }))
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(anyhow!("Graph PATCH event: {}", resp.text().await?));
        }
        Ok(())
    }

    async fn delete_event(&self, _calendar_id: &str, event_id: &str) -> Result<()> {
        let remote = event_id.split(':').skip(1).collect::<Vec<_>>().join(":");
        self.delete(&format!("/me/events/{remote}")).await
    }

    async fn respond(&self, _calendar_id: &str, event_id: &str, response: ResponseStatus) -> Result<()> {
        let remote = event_id.split(':').skip(1).collect::<Vec<_>>().join(":");
        let action = match response {
            ResponseStatus::Accepted => "accept",
            ResponseStatus::Declined => "decline",
            ResponseStatus::Tentative => "tentativelyAccept",
            _ => return Err(anyhow!("response {response:?} is not an RSVP action")),
        };
        self.post(
            &format!("/me/events/{remote}/{action}"),
            serde_json::json!({ "sendResponse": true }),
        )
        .await?;
        Ok(())
    }
}

// ---- Folder management + contacts (Graph) --------------------------------
// Folders map to /me/mailFolders (create = POST, rename = PATCH displayName,
// delete = DELETE). Nested folders are Graph childFolders; v1 syncs the
// top level plus one level of children by display path.

impl GraphProvider {
    async fn folder_id_by_name(&self, name: &str) -> Result<String> {
        let v = self.get("/me/mailFolders?$top=100&$select=id,displayName").await?;
        if let Some(arr) = v.get("value").and_then(|x| x.as_array()) {
            for f in arr {
                if f.get("displayName").and_then(|x| x.as_str()) == Some(name) {
                    if let Some(id) = f.get("id").and_then(|x| x.as_str()) {
                        return Ok(id.to_string());
                    }
                }
            }
        }
        Err(anyhow!("Graph mailFolder not found: {name}"))
    }

    async fn send_json(&self, method: &str, path: &str, body: serde_json::Value) -> Result<serde_json::Value> {
        let token = self.token().await?;
        let url = format!("{GRAPH}{path}");
        let req = match method {
            "POST" => self.http.post(url),
            "PATCH" => self.http.patch(url),
            _ => self.http.delete(url),
        };
        let resp = req.bearer_auth(token).json(&body).send().await?;
        if !resp.status().is_success() {
            return Err(anyhow!("Graph {method} {path} failed: {}", resp.status()));
        }
        Ok(resp.json().await.unwrap_or(serde_json::Value::Null))
    }

    pub async fn graph_create_folder(&self, name: &str) -> Result<()> {
        self.send_json("POST", "/me/mailFolders", serde_json::json!({ "displayName": name })).await?;
        Ok(())
    }
    pub async fn graph_rename_folder(&self, old: &str, new: &str) -> Result<()> {
        let id = self.folder_id_by_name(old).await?;
        self.send_json("PATCH", &format!("/me/mailFolders/{id}"), serde_json::json!({ "displayName": new })).await?;
        Ok(())
    }
    pub async fn graph_delete_folder(&self, name: &str) -> Result<()> {
        let id = self.folder_id_by_name(name).await?;
        self.send_json("DELETE", &format!("/me/mailFolders/{id}"), serde_json::Value::Null).await?;
        Ok(())
    }

    /// Graph contacts → core Contact (source of truth remains the drive
    /// export; this is the account sync channel).
    pub async fn graph_list_contacts(&self) -> Result<Vec<northbound_core::contacts::Contact>> {
        let v = self.get("/me/contacts?$top=200&$select=id,displayName,emailAddresses,mobilePhone,companyName").await?;
        let mut out = Vec::new();
        if let Some(arr) = v.get("value").and_then(|x| x.as_array()) {
            for c in arr {
                let emails = c.get("emailAddresses").and_then(|x| x.as_array())
                    .map(|a| a.iter().filter_map(|e| e.get("address").and_then(|y| y.as_str()).map(|y| y.to_string())).collect())
                    .unwrap_or_default();
                out.push(northbound_core::contacts::Contact {
                    id: format!("graph-contact-{}", c.get("id").and_then(|x| x.as_str()).unwrap_or_default()),
                    name: c.get("displayName").and_then(|x| x.as_str()).unwrap_or_default().to_string(),
                    emails,
                    phones: c.get("mobilePhone").and_then(|x| x.as_str()).map(|y| vec![y.to_string()]).unwrap_or_default(),
                    org: c.get("companyName").and_then(|x| x.as_str()).map(|y| y.to_string()),
                    notes: String::new(),
                    groups: Vec::new(),
                    source: "graph".into(),
                    remote_id: c.get("id").and_then(|x| x.as_str()).map(|y| y.to_string()),
                    custom: Default::default(),
                    updated_at: Utc::now(),
                });
            }
        }
        Ok(out)
    }

    pub async fn graph_create_contact(&self, c: &northbound_core::contacts::Contact) -> Result<String> {
        let body = serde_json::json!({
            "displayName": c.name,
            "emailAddresses": c.emails.iter().map(|e| serde_json::json!({ "address": e })).collect::<Vec<_>>(),
            "companyName": c.org.clone().unwrap_or_default()
        });
        let v = self.send_json("POST", "/me/contacts", body).await?;
        Ok(v.get("id").and_then(|x| x.as_str()).unwrap_or_default().to_string())
    }
}
