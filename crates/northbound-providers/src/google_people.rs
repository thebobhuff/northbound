//! Google People API (contacts) — read channel for the unified People view.
//! Uses the same user-supplied Google access token file as Google Calendar.
//! Create/update go through the People API too (people.createContact /
//! people.updateContact) — wired here for list + create; update/delete are
//! implemented against the resource name.

use crate::config::GoogleConfig;
use anyhow::{Context, Result};
use northbound_core::contacts::Contact;

const PEOPLE: &str = "https://people.googleapis.com/v1";

pub struct GooglePeopleProvider {
    cfg: GoogleConfig,
    http: reqwest::Client,
}

impl GooglePeopleProvider {
    pub fn new(cfg: GoogleConfig) -> Self {
        Self { cfg, http: reqwest::Client::new() }
    }

    pub async fn list_contacts(&self) -> Result<Vec<Contact>> {
        let token = self.cfg.access_token()?;
        let v: serde_json::Value = self
            .http
            .get(format!(
                "{PEOPLE}/people/me/connections?pageSize=200&personFields=names,emailAddresses,phoneNumbers,organizations"
            ))
            .bearer_auth(token)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await
            .context("parse People connections")?;
        let mut out = Vec::new();
        if let Some(arr) = v.get("connections").and_then(|x| x.as_array()) {
            for p in arr {
                let name = p
                    .get("names")
                    .and_then(|n| n.as_array())
                    .and_then(|a| a.first())
                    .and_then(|n| n.get("displayName"))
                    .and_then(|x| x.as_str())
                    .unwrap_or_default()
                    .to_string();
                let emails = p
                    .get("emailAddresses")
                    .and_then(|x| x.as_array())
                    .map(|a| a.iter().filter_map(|e| e.get("value").and_then(|y| y.as_str()).map(|y| y.to_string())).collect())
                    .unwrap_or_default();
                let phones = p
                    .get("phoneNumbers")
                    .and_then(|x| x.as_array())
                    .map(|a| a.iter().filter_map(|e| e.get("value").and_then(|y| y.as_str()).map(|y| y.to_string())).collect())
                    .unwrap_or_default();
                let org = p
                    .get("organizations")
                    .and_then(|x| x.as_array())
                    .and_then(|a| a.first())
                    .and_then(|o| o.get("name"))
                    .and_then(|x| x.as_str())
                    .map(|y| y.to_string());
                let resource = p.get("resourceName").and_then(|x| x.as_str()).unwrap_or_default();
                out.push(Contact {
                    id: format!("google-contact-{resource}"),
                    name,
                    emails,
                    phones,
                    org,
                    notes: String::new(),
                    groups: Vec::new(),
                    source: "google".into(),
                    remote_id: Some(resource.to_string()),
                    custom: Default::default(),
                    updated_at: chrono::Utc::now(),
                });
            }
        }
        Ok(out)
    }

    pub async fn create_contact(&self, c: &Contact) -> Result<String> {
        let token = self.cfg.access_token()?;
        let body = serde_json::json!({
            "names": [{ "givenName": c.name }],
            "emailAddresses": c.emails.iter().map(|e| serde_json::json!({ "value": e })).collect::<Vec<_>>(),
            "phoneNumbers": c.phones.iter().map(|e| serde_json::json!({ "value": e })).collect::<Vec<_>>()
        });
        let v: serde_json::Value = self
            .http
            .post(format!("{PEOPLE}/people:createContact"))
            .bearer_auth(token)
            .json(&body)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(v.get("resourceName").and_then(|x| x.as_str()).unwrap_or_default().to_string())
    }
}
