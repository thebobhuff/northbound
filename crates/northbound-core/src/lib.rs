//! northbound-core: provider-agnostic mail/calendar model, SQLite local store,
//! HTML sanitize + render-block conversion, and provider traits.
//! The app is called Northbound; "northbound" is the crate/binary prefix.

pub mod contacts;
pub mod contacts_drive;
pub mod demo;
pub mod focus;
pub mod folders;
pub mod html;
pub mod model;
pub mod permissions;
pub mod provider;
pub mod settings_doc;
pub mod signatures;
pub mod store;
pub mod store_ext;

pub use contacts::Contact;
pub use model::*;
pub use provider::{CalendarProvider, MailProvider};
pub use store::Store;
