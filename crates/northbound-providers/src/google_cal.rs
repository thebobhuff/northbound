//! Google Calendar provider (Calendar API v3 over REST) for Gmail/Google
//! accounts. Access token comes from the user's own OAuth flow (token file);
//! see README for the auth story. Events map into the same unified model as
//! Graph events, so the UI shows one merged calendar.

use crate::config::GoogleConfig;
use anyhow::{anyhow, Result};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use northbound_core::model::*;
use northbound_core::CalendarProvider;

const API: &str = "https://www.googleapis.com/calendar/v3";

pub struct GoogleCalendarProvider {
    cfg: GoogleConfig,
    http: reqwest::Client,
}

impl GoogleCalendarProvider {
    pub fn new(cfg: GoogleConfig) -> Self {
        Self { cfg, http: reqwest::Client::new() }
    }

    async fn get(&self, path: &str) -> Result<serde_json::Value> {
        let resp = self
            .http
            .get(format!("{API}{path}"))
            .bearer_auth(self.cfg.access_token()?)
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(anyhow!("Google Calendar GET {path}: {}", resp.text().await?));
        }
        Ok(resp.json().await?)
    }
}

fn google_event(v: &serde_json::Value, account_id: &str, calendar_id: &str) -> CalendarEvent {
    let get = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_string();
    let when = |k: &str| {
        let node = v.get(k);
        if let Some(dt) = node.and_then(|n| n.get("dateTime")).and_then(|x| x.as_str()) {
            DateTime::parse_from_rfc3339(dt)
                .map(|d| d.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now())
        } else if let Some(d) = node.and_then(|n| n.get("date")).and_then(|x| x.as_str()) {
            chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d")
                .map(|nd| DateTime::from_naive_utc_and_offset(nd.and_hms_opt(0, 0, 0).unwrap(), Utc))
                .unwrap_or_else(|_| Utc::now())
        } else {
            Utc::now()
        }
    };
    let attendees = v
        .get("attendees")
        .and_then(|x| x.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|a| {
                    let response = match a.get("responseStatus").and_then(|x| x.as_str()) {
                        Some("accepted") => ResponseStatus::Accepted,
                        Some("declined") => ResponseStatus::Declined,
                        Some("tentative") => ResponseStatus::Tentative,
                        _ => ResponseStatus::NeedsAction,
                    };
                    Some(Attendee {
                        email: a.get("email")?.as_str()?.to_string(),
                        name: a.get("displayName").and_then(|x| x.as_str()).map(|s| s.to_string()),
                        response,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let my_response = v
        .get("attendees")
        .and_then(|x| x.as_array())
        .and_then(|arr| {
            arr.iter()
                .find(|a| a.get("self").and_then(|s| s.as_bool()) == Some(true))
                .and_then(|a| a.get("responseStatus"))
                .and_then(|x| x.as_str())
                .map(|s| match s {
                    "accepted" => ResponseStatus::Accepted,
                    "declined" => ResponseStatus::Declined,
                    "tentative" => ResponseStatus::Tentative,
                    _ => ResponseStatus::NeedsAction,
                })
        })
        .unwrap_or(ResponseStatus::Organizer);
    CalendarEvent {
        id: format!("{account_id}:{}", get("id")),
        calendar_id: calendar_id.to_string(),
        title: get("summary"),
        start: when("start"),
        end: when("end"),
        all_day: v.get("start").and_then(|s| s.get("date")).is_some(),
        location: v.get("location").and_then(|x| x.as_str()).map(|s| s.to_string()),
        description: v.get("description").and_then(|x| x.as_str()).map(|s| s.to_string()),
        organizer: v
            .get("organizer")
            .and_then(|o| o.get("email"))
            .and_then(|x| x.as_str())
            .map(|s| s.to_string()),
        attendees,
        my_response,
        // Google Meet links live in conferenceData; there is no Teams concept here.
        teams_join_url: None,
        is_online_meeting: v.get("hangoutLink").is_some(),
    }
}

#[async_trait]
impl CalendarProvider for GoogleCalendarProvider {
    fn account_id(&self) -> &str {
        &self.cfg.account_id
    }

    async fn list_calendars(&self) -> Result<Vec<Calendar>> {
        let v = self.get("/users/me/calendarList?maxResults=50").await?;
        let mut out = Vec::new();
        if let Some(arr) = v.get("items").and_then(|x| x.as_array()) {
            for c in arr {
                let id = c.get("id").and_then(|x| x.as_str()).unwrap_or_default();
                out.push(Calendar {
                    id: format!("{}:{id}", self.cfg.account_id),
                    account_id: self.cfg.account_id.clone(),
                    name: c.get("summary").and_then(|x| x.as_str()).unwrap_or_default().to_string(),
                    source: CalendarSource::Google,
                    color: c
                        .get("backgroundColor")
                        .and_then(|x| x.as_str())
                        .unwrap_or("#34a853")
                        .to_string(),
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
            "/calendars/{}/events?timeMin={}&timeMax={}&singleEvents=true&orderBy=startTime&maxResults=100",
            urlencoding::encode(&remote),
            urlencoding::encode(&from.to_rfc3339()),
            urlencoding::encode(&to.to_rfc3339())
        );
        let v = self.get(&path).await?;
        let mut out = Vec::new();
        if let Some(arr) = v.get("items").and_then(|x| x.as_array()) {
            for e in arr {
                out.push(google_event(e, &self.cfg.account_id, calendar_id));
            }
        }
        Ok(out)
    }

    async fn create_event(&self, ev: &NewEvent) -> Result<CalendarEvent> {
        let remote = ev.calendar_id.split(':').skip(1).collect::<Vec<_>>().join(":");
        let body = serde_json::json!({
            "summary": ev.title,
            "start": { "dateTime": ev.start.to_rfc3339() },
            "end": { "dateTime": ev.end.to_rfc3339() },
            "location": ev.location,
            "description": ev.description,
            "attendees": ev.invitees.iter().map(|e| serde_json::json!({ "email": e })).collect::<Vec<_>>(),
        });
        let resp = self
            .http
            .post(format!("{API}/calendars/{}/events?sendUpdates=all", urlencoding::encode(&remote)))
            .bearer_auth(self.cfg.access_token()?)
            .json(&body)
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(anyhow!("Google Calendar insert: {}", resp.text().await?));
        }
        let v: serde_json::Value = resp.json().await?;
        Ok(google_event(&v, &self.cfg.account_id, &ev.calendar_id))
    }

    async fn update_event(&self, ev: &CalendarEvent) -> Result<()> {
        let remote_cal = ev.calendar_id.split(':').skip(1).collect::<Vec<_>>().join(":");
        let remote_id = ev.id.split(':').skip(1).collect::<Vec<_>>().join(":");
        let resp = self
            .http
            .patch(format!(
                "{API}/calendars/{}/events/{}",
                urlencoding::encode(&remote_cal),
                urlencoding::encode(&remote_id)
            ))
            .bearer_auth(self.cfg.access_token()?)
            .json(&serde_json::json!({ "summary": ev.title }))
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(anyhow!("Google Calendar patch: {}", resp.text().await?));
        }
        Ok(())
    }

    async fn delete_event(&self, calendar_id: &str, event_id: &str) -> Result<()> {
        let remote_cal = calendar_id.split(':').skip(1).collect::<Vec<_>>().join(":");
        let remote_id = event_id.split(':').skip(1).collect::<Vec<_>>().join(":");
        let resp = self
            .http
            .delete(format!(
                "{API}/calendars/{}/events/{}?sendUpdates=all",
                urlencoding::encode(&remote_cal),
                urlencoding::encode(&remote_id)
            ))
            .bearer_auth(self.cfg.access_token()?)
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(anyhow!("Google Calendar delete: {}", resp.text().await?));
        }
        Ok(())
    }

    async fn respond(&self, calendar_id: &str, event_id: &str, response: ResponseStatus) -> Result<()> {
        // Google models RSVP as patching your own attendee entry.
        let remote_cal = calendar_id.split(':').skip(1).collect::<Vec<_>>().join(":");
        let remote_id = event_id.split(':').skip(1).collect::<Vec<_>>().join(":");
        let status = match response {
            ResponseStatus::Accepted => "accepted",
            ResponseStatus::Declined => "declined",
            ResponseStatus::Tentative => "tentative",
            _ => return Err(anyhow!("response {response:?} is not an RSVP action")),
        };
        // Fetch current attendees, flip ours, patch back.
        let v = self
            .get(&format!(
                "/calendars/{}/events/{}",
                urlencoding::encode(&remote_cal),
                urlencoding::encode(&remote_id)
            ))
            .await?;
        let mut attendees = v.get("attendees").cloned().unwrap_or(serde_json::json!([]));
        if let Some(arr) = attendees.as_array_mut() {
            for a in arr.iter_mut() {
                if a.get("self").and_then(|s| s.as_bool()) == Some(true) {
                    a["responseStatus"] = serde_json::json!(status);
                }
            }
        }
        let resp = self
            .http
            .patch(format!(
                "{API}/calendars/{}/events/{}?sendUpdates=all",
                urlencoding::encode(&remote_cal),
                urlencoding::encode(&remote_id)
            ))
            .bearer_auth(self.cfg.access_token()?)
            .json(&serde_json::json!({ "attendees": attendees }))
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(anyhow!("Google Calendar respond: {}", resp.text().await?));
        }
        Ok(())
    }
}
