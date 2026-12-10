//! Focused Inbox — the flagship feature.
//!
//! Every inbox message is classified **Focused** or **Other** by a transparent,
//! explainable rule engine (never a black box): each classification carries a
//! human-readable `reason` ("why is this Focused?") and a `source`
//! (rule / learned / heuristic / manual / agent). AI agents drive it through
//! the MCP tools (get_focused_inbox, triage_message, set_focus_rules,
//! learn_from_feedback, bulk_triage, get_daily_digest); the user can do the
//! same in the desktop UI and edit the same rules there.
//!
//! Precedence: manual/agent override → never rules → other keywords →
//! always rules → focus keywords → learned sender history → automated-mail
//! heuristic → flagged → default Focused.

use crate::model::*;
use crate::store::Store;
use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Bucket {
    Focused,
    Other,
}

impl Bucket {
    pub fn as_str(&self) -> &'static str {
        match self {
            Bucket::Focused => "focused",
            Bucket::Other => "other",
        }
    }
    pub fn parse(s: &str) -> Bucket {
        if s.eq_ignore_ascii_case("other") {
            Bucket::Other
        } else {
            Bucket::Focused
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Classification {
    pub bucket: Bucket,
    /// Plain-language explanation, shown in the UI and returned by MCP.
    pub reason: String,
    /// rule | learned | heuristic | manual | agent | default
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FocusRules {
    pub always_focus_senders: Vec<String>,
    pub always_focus_domains: Vec<String>,
    /// Senders/domains that always land in Other.
    pub always_other_senders: Vec<String>,
    pub always_other_domains: Vec<String>,
    pub focus_keywords: Vec<String>,
    pub other_keywords: Vec<String>,
    /// Newsletters / notification bots / no-reply senders go to Other.
    pub other_if_automated: bool,
    /// Flagged mail is always Focused.
    pub focus_if_flagged: bool,
}

impl Default for FocusRules {
    fn default() -> Self {
        Self {
            always_focus_senders: Vec::new(),
            always_focus_domains: Vec::new(),
            always_other_senders: Vec::new(),
            always_other_domains: Vec::new(),
            focus_keywords: Vec::new(),
            other_keywords: vec!["unsubscribe".into(), "newsletter".into()],
            other_if_automated: true,
            focus_if_flagged: true,
        }
    }
}

/// Extract a bare lowercase email from "Name <a@b.c>" or "a@b.c".
pub fn extract_email(sender: &str) -> String {
    let s = sender.trim();
    if let (Some(a), Some(b)) = (s.find('<'), s.find('>')) {
        if b > a {
            return s[a + 1..b].trim().to_lowercase();
        }
    }
    s.to_lowercase()
}

pub fn domain_of(email: &str) -> String {
    email.rsplit('@').next().unwrap_or_default().to_string()
}

fn contains(list: &[String], needle: &str) -> bool {
    list.iter().any(|x| x.trim().eq_ignore_ascii_case(needle))
}

const AUTOMATED_MARKERS: &[&str] = &[
    "noreply", "no-reply", "no_reply", "notifications", "notification",
    "newsletter", "mailer-daemon", "postmaster", "donotreply", "do-not-reply",
    "alerts@", "digest@", "updates@", "bounce",
];

/// Classify one message. Pure function of (message, rules, learned counts,
/// stored override) — fully explainable, no ML black box in v1.
pub fn classify(
    msg: &Message,
    rules: &FocusRules,
    learned: Option<(i64, i64)>, // (focused_count, other_count) for this sender
    override_: Option<&Classification>,
) -> Classification {
    if let Some(o) = override_ {
        return o.clone();
    }
    let email = extract_email(&msg.sender);
    let domain = domain_of(&email);
    let subject_l = msg.subject.to_lowercase();
    let body_l = msg.body_text.to_lowercase();

    if contains(&rules.always_other_senders, &email) {
        return Classification {
            bucket: Bucket::Other,
            reason: format!("{email} is on your 'always Other' sender list"),
            source: "rule".into(),
        };
    }
    if contains(&rules.always_other_domains, &domain) {
        return Classification {
            bucket: Bucket::Other,
            reason: format!("Domain {domain} is on your 'always Other' list"),
            source: "rule".into(),
        };
    }
    for kw in &rules.other_keywords {
        let kw = kw.to_lowercase();
        if !kw.is_empty() && (subject_l.contains(&kw) || body_l.contains(&kw)) {
            return Classification {
                bucket: Bucket::Other,
                reason: format!("Matches your 'Other' keyword “{kw}”"),
                source: "rule".into(),
            };
        }
    }
    if contains(&rules.always_focus_senders, &email) {
        return Classification {
            bucket: Bucket::Focused,
            reason: format!("{email} is on your 'always Focused' sender list"),
            source: "rule".into(),
        };
    }
    if contains(&rules.always_focus_domains, &domain) {
        return Classification {
            bucket: Bucket::Focused,
            reason: format!("Domain {domain} is on your 'always Focused' list"),
            source: "rule".into(),
        };
    }
    for kw in &rules.focus_keywords {
        let kw = kw.to_lowercase();
        if !kw.is_empty() && (subject_l.contains(&kw) || body_l.contains(&kw)) {
            return Classification {
                bucket: Bucket::Focused,
                reason: format!("Matches your Focused keyword “{kw}”"),
                source: "rule".into(),
            };
        }
    }
    if let Some((f, o)) = learned {
        if f >= 2 && f > o {
            return Classification {
                bucket: Bucket::Focused,
                reason: format!("Learned: you've moved mail from {email} to Focused {f} times"),
                source: "learned".into(),
            };
        }
        if o >= 2 && o > f {
            return Classification {
                bucket: Bucket::Other,
                reason: format!("Learned: you've moved mail from {email} to Other {o} times"),
                source: "learned".into(),
            };
        }
    }
    if rules.focus_if_flagged && msg.is_flagged {
        return Classification {
            bucket: Bucket::Focused,
            reason: "You flagged this message".into(),
            source: "rule".into(),
        };
    }
    if rules.other_if_automated {
        if AUTOMATED_MARKERS.iter().any(|m| email.contains(m)) {
            return Classification {
                bucket: Bucket::Other,
                reason: format!("{email} looks like an automated/bulk sender"),
                source: "heuristic".into(),
            };
        }
        if body_l.contains("unsubscribe") && !msg.recipients.is_empty() {
            return Classification {
                bucket: Bucket::Other,
                reason: "Contains an unsubscribe link — looks like bulk mail".into(),
                source: "heuristic".into(),
            };
        }
    }
    Classification {
        bucket: Bucket::Focused,
        reason: "From a person, and no 'Other' rule matched".into(),
        source: "default".into(),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ClassifiedMessage {
    pub message: Message,
    pub classification: Classification,
}

#[derive(Debug, Clone, Serialize)]
pub struct DailyDigest {
    pub focused_unread: usize,
    pub focused_total: usize,
    pub other_total: usize,
    pub top_focused_senders: Vec<(String, usize)>,
    pub pending_drafts: usize,
    pub events_today: usize,
}

impl Store {
    // ---- focus rules persistence ----
    pub fn get_focus_rules(&self) -> Result<FocusRules> {
        Ok(self
            .get_setting("focus_rules")?
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default())
    }

    pub fn save_focus_rules(&self, rules: &FocusRules) -> Result<()> {
        self.set_setting("focus_rules", &serde_json::to_string(rules)?)
    }

    // ---- classification persistence ----
    pub fn get_classification(&self, message_id: &str) -> Result<Option<Classification>> {
        self.get_focus_row(message_id)
    }

    pub fn set_classification(&self, message_id: &str, c: &Classification) -> Result<()> {
        self.set_focus_row(message_id, c)
    }

    /// Classify (or return the stored classification of) a message.
    /// VIP senders always land in Focused regardless of focus rules (only a
    /// per-message manual/agent override beats VIP).
    pub fn classify_message(&self, msg: &Message) -> Result<Classification> {
        let rules = self.get_focus_rules()?;
        let stored = self.get_focus_row(&msg.id)?;
        let is_override = stored
            .as_ref()
            .map(|c| c.source == "manual" || c.source == "agent")
            .unwrap_or(false);
        if !is_override && self.is_vip(&extract_email(&msg.sender))? {
            let c = Classification {
                bucket: Bucket::Focused,
                reason: "★ Sender is on your VIP list — VIP mail always lands in Focused".into(),
                source: "vip".into(),
            };
            if stored.as_ref() != Some(&c) {
                self.set_focus_row(&msg.id, &c)?;
            }
            return Ok(c);
        }
        let learned = self.learned_counts(&extract_email(&msg.sender))?;
        let c = classify(
            msg,
            &rules,
            learned,
            if is_override { stored.as_ref() } else { None },
        );
        if stored.as_ref() != Some(&c) {
            self.set_focus_row(&msg.id, &c)?;
        }
        Ok(c)
    }

    /// Classify every unclassified message in an account's Inbox.
    /// Returns (focused, other) counts for the batch.
    pub fn bulk_triage(&self, account_id: &str) -> Result<(usize, usize)> {
        let msgs = self.list_messages(account_id, "Inbox", 1000)?;
        let (mut f, mut o) = (0, 0);
        for m in &msgs {
            match self.classify_message(m)?.bucket {
                Bucket::Focused => f += 1,
                Bucket::Other => o += 1,
            }
        }
        Ok((f, o))
    }

    /// Messages of one bucket in an account's Inbox, with reasons.
    pub fn inbox_by_bucket(&self, account_id: &str, bucket: Bucket, limit: u32) -> Result<Vec<ClassifiedMessage>> {
        let msgs = self.list_messages(account_id, "Inbox", 1000)?;
        let mut out = Vec::new();
        for m in msgs {
            let c = self.classify_message(&m)?;
            if c.bucket == bucket {
                out.push(ClassifiedMessage { message: m, classification: c });
            }
            if out.len() >= limit as usize {
                break;
            }
        }
        Ok(out)
    }

    /// Record a human/agent triage decision: stores the override and feeds the
    /// learned sender history used by future classifications.
    pub fn learn_from_feedback(&self, message_id: &str, bucket: Bucket, source: &str) -> Result<Classification> {
        let msg = self
            .get_message(message_id)?
            .ok_or_else(|| anyhow::anyhow!("message not found: {message_id}"))?;
        let c = Classification {
            bucket,
            reason: match source {
                "agent" => format!("Moved to {} by an AI agent via MCP", bucket.as_str()),
                _ => format!("You moved this to {}", bucket.as_str()),
            },
            source: source.to_string(),
        };
        self.set_focus_row(message_id, &c)?;
        self.bump_learned(&extract_email(&msg.sender), bucket)?;
        Ok(c)
    }

    pub fn daily_digest(&self, account_id: &str) -> Result<DailyDigest> {
        let focused = self.inbox_by_bucket(account_id, Bucket::Focused, 1000)?;
        let other = self.inbox_by_bucket(account_id, Bucket::Other, 1000)?;
        let focused_unread = focused.iter().filter(|cm| !cm.message.is_read).count();
        let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for cm in &focused {
            *counts.entry(extract_email(&cm.message.sender)).or_default() += 1;
        }
        let mut top: Vec<(String, usize)> = counts.into_iter().collect();
        top.sort_by(|a, b| b.1.cmp(&a.1));
        top.truncate(5);
        let now = chrono::Utc::now();
        let start = now.date_naive().and_hms_opt(0, 0, 0).unwrap();
        let from = chrono::DateTime::from_naive_utc_and_offset(start, chrono::Utc);
        let events_today = self.list_events(from, from + chrono::Duration::days(1))?.len();
        Ok(DailyDigest {
            focused_unread,
            focused_total: focused.len(),
            other_total: other.len(),
            top_focused_senders: top,
            pending_drafts: self.count_drafts(Some(DraftStatus::Pending))?
                + self.count_drafts(Some(DraftStatus::Edited))?,
            events_today,
        })
    }
}
