//! northbound-providers: real backends behind northbound-core's traits.
//! - `imap_provider`: any IMAP/SMTP mailbox
//! - `graph`: Microsoft 365 mail + calendar (incl. Teams meetings on events)
//!   via Microsoft Graph, OAuth2 device-code auth
//! - `google_cal`: Google Calendar (Calendar API v3)
//! No credentials are bundled or invented; config references env vars / token
//! files the user supplies.

pub mod config;
pub mod google_people;
pub mod google_cal;
pub mod graph;
pub mod imap_provider;

pub use config::{GoogleConfig, GraphConfig, ImapConfig};
pub use google_cal::GoogleCalendarProvider;
pub use google_people::GooglePeopleProvider;
pub use graph::GraphProvider;
pub use imap_provider::ImapProvider;
