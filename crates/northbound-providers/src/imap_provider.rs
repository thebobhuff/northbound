//! Generic IMAP + SMTP provider (any standards-based mailbox: Gmail via IMAP,
//! Fastmail, self-hosted, …). TLS via tokio-native-tls. Bodies parsed with
//! mail-parser into the core model (text + HTML parts kept separately).

use crate::config::ImapConfig;
use anyhow::{anyhow, Context, Result};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use futures::TryStreamExt;
use lettre::{
    message::{header::ContentType, MultiPart, SinglePart},
    transport::smtp::authentication::Credentials,
    AsyncSmtpTransport, AsyncTransport, Message as LettreMessage, Tokio1Executor,
};
use mail_parser::MessageParser;
use northbound_core::model::*;
use northbound_core::MailProvider;

pub struct ImapProvider {
    cfg: ImapConfig,
}

impl ImapProvider {
    pub fn new(cfg: ImapConfig) -> Self {
        Self { cfg }
    }

    async fn connect(
        &self,
    ) -> Result<async_imap::Session<tokio_util::compat::Compat<tokio_native_tls::TlsStream<tokio::net::TcpStream>>>> {
        let tcp = tokio::net::TcpStream::connect((self.cfg.imap_host.as_str(), self.cfg.imap_port))
            .await
            .context("IMAP TCP connect")?;
        let cx = native_tls::TlsConnector::builder().build()?;
        let connector = tokio_native_tls::TlsConnector::from(cx);
        let tls = connector
            .connect(&self.cfg.imap_host, tcp)
            .await
            .context("IMAP TLS handshake")?;
        use tokio_util::compat::TokioAsyncReadCompatExt;
        let client = async_imap::Client::new(tls.compat());
        let session = client
            .login(&self.cfg.username, self.cfg.password()?)
            .await
            .map_err(|(e, _)| anyhow!("IMAP login failed: {e}"))?;
        Ok(session)
    }
}

#[async_trait]
impl MailProvider for ImapProvider {
    fn account_id(&self) -> &str {
        &self.cfg.account_id
    }

    async fn list_folders(&self) -> Result<Vec<Folder>> {
        let mut session = self.connect().await?;
        let mut out = Vec::new();
        {
            let mut stream = session.list(None, Some("*")).await?;
            while let Some(name) = stream.try_next().await? {
                let folder = name.name().to_string();
                // Counts come from a SELECT; kept cheap here (0) — sync fills real
                // counts when it fetches. See README roadmap (folder status).
                out.push(Folder { account_id: self.cfg.account_id.clone(), name: folder, total: 0, unread: 0 });
            }
        }
        session.logout().await.ok();
        Ok(out)
    }

    async fn fetch_messages(&self, folder: &str, limit: u32) -> Result<Vec<Message>> {
        let mut session = self.connect().await?;
        let mailbox = session.select(folder).await?;
        let total = mailbox.exists;
        if total == 0 {
            session.logout().await.ok();
            return Ok(Vec::new());
        }
        let start = total.saturating_sub(limit.saturating_sub(1)).max(1);
        let seq = format!("{start}:{total}");
        let mut out = Vec::new();
        {
        let mut stream = session
            .fetch(&seq, "(UID FLAGS BODY.PEEK[])")
            .await?;
        while let Some(fetch) = stream.try_next().await? {
            let Some(raw) = fetch.body() else { continue };
            let Some(parsed) = MessageParser::default().parse(raw) else { continue };
            let uid = fetch.uid.unwrap_or_default();
            let sender = flatten_addresses(parsed.from())
                .first()
                .map(|(name, addr)| match name {
                    Some(n) => format!("{n} <{addr}>"),
                    None => addr.clone(),
                })
                .unwrap_or_default();
            let recipients: Vec<String> = flatten_addresses(parsed.to())
                .into_iter()
                .map(|(_, addr)| addr)
                .collect();
            let date: DateTime<Utc> = parsed
                .date()
                .and_then(|d| DateTime::from_timestamp(d.to_timestamp(), 0))
                .unwrap_or_else(Utc::now);
            let flags: Vec<String> = fetch.flags().map(|f| format!("{f:?}")).collect();
            out.push(Message {
                id: format!("{}:{folder}:{uid}", self.cfg.account_id),
                account_id: self.cfg.account_id.clone(),
                folder: folder.to_string(),
                remote_id: Some(uid.to_string()),
                sender,
                recipients,
                subject: parsed.subject().unwrap_or("(no subject)").to_string(),
                date,
                body_text: parsed.body_text(0).map(|c| c.to_string()).unwrap_or_default(),
                body_html: parsed.body_html(0).map(|c| c.to_string()),
                is_read: flags.iter().any(|f| f.contains("Seen")),
                is_flagged: flags.iter().any(|f| f.contains("Flagged")),
                has_attachments: parsed.attachment_count() > 0,
            });
        }
        }
        session.logout().await.ok();
        out.reverse();
        Ok(out)
    }

    async fn send(&self, msg: &OutgoingMessage) -> Result<()> {
        let mut builder = LettreMessage::builder().subject(&msg.subject);
        builder = builder.from(self.cfg.email.parse().map_err(|e| anyhow!("bad From: {e}"))?);
        for to in &msg.to {
            builder = builder.to(to.parse().map_err(|e| anyhow!("bad To: {e}"))?);
        }
        for cc in &msg.cc {
            builder = builder.cc(cc.parse().map_err(|e| anyhow!("bad Cc: {e}"))?);
        }
        let email = match &msg.body_html {
            Some(html) => builder.multipart(
                MultiPart::alternative()
                    .singlepart(SinglePart::builder().header(ContentType::TEXT_PLAIN).body(msg.body_text.clone()))
                    .singlepart(SinglePart::builder().header(ContentType::TEXT_HTML).body(html.clone())),
            )?,
            None => builder.body(msg.body_text.clone())?,
        };
        let creds = Credentials::new(self.cfg.username.clone(), self.cfg.password()?);
        let mailer = AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&self.cfg.smtp_host)?
            .port(self.cfg.smtp_port)
            .credentials(creds)
            .build();
        mailer.send(email).await?;
        Ok(())
    }

    async fn set_read(&self, remote_id: &str, folder: &str, read: bool) -> Result<()> {
        let mut session = self.connect().await?;
        session.select(folder).await?;
        let flag = if read { "+FLAGS" } else { "-FLAGS" };
        {
            let mut stream = session
                .uid_store(remote_id, format!("{flag} (\\Seen)"))
                .await?;
            while stream.try_next().await?.is_some() {}
        }
        session.logout().await.ok();
        Ok(())
    }
}

/// Flatten mail-parser's Address (list or group) into (name, email) pairs.
fn flatten_addresses(addr: Option<&mail_parser::Address>) -> Vec<(Option<String>, String)> {
    let mut out = Vec::new();
    match addr {
        Some(mail_parser::Address::List(list)) => {
            for a in list {
                if let Some(e) = &a.address {
                    out.push((a.name.as_ref().map(|n| n.to_string()), e.to_string()));
                }
            }
        }
        Some(mail_parser::Address::Group(groups)) => {
            for g in groups {
                for a in &g.addresses {
                    if let Some(e) = &a.address {
                        out.push((a.name.as_ref().map(|n| n.to_string()), e.to_string()));
                    }
                }
            }
        }
        None => {}
    }
    out
}

// ---- Folder management (IMAP CREATE / RENAME / DELETE) --------------------
// Local folder paths use "/"; IMAP hierarchy delimiter is discovered per
// server in list_folders — v1 servers overwhelmingly use "/" or "."; we send
// the path as-is and let the server validate.

impl ImapProvider {
    pub async fn imap_create_folder(&self, name: &str) -> Result<()> {
        let mut session = self.connect().await?;
        session.create(name).await?;
        session.logout().await.ok();
        Ok(())
    }
    pub async fn imap_rename_folder(&self, old: &str, new: &str) -> Result<()> {
        let mut session = self.connect().await?;
        session.rename(old, new).await?;
        session.logout().await.ok();
        Ok(())
    }
    pub async fn imap_delete_folder(&self, name: &str) -> Result<()> {
        let mut session = self.connect().await?;
        session.delete(name).await?;
        session.logout().await.ok();
        Ok(())
    }
    pub async fn imap_move_message(&self, remote_uid: &str, from: &str, to: &str) -> Result<()> {
        let mut session = self.connect().await?;
        session.select(from).await?;
        session.uid_copy(remote_uid, to).await?;
        {
            let mut stream = session
                .uid_store(remote_uid, "+FLAGS (\\Deleted)")
                .await?;
            while stream.try_next().await?.is_some() {}
        }
        session.expunge().await?;
        session.logout().await.ok();
        Ok(())
    }
}
