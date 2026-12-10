//! Extension (plugin) system — the UI is built to be extended from day one.
//!
//! An extension can:
//! - add a **panel** rendered in the sidebar stack (`panel`), and
//! - register **commands** shown as buttons in its panel / the command row
//!   (`commands` + `run_command`).
//!
//! Extensions are compiled in for v1 (a registry in `register_extensions`);
//! the trait boundary is the stable surface a future dynamic loader (dylib /
//! WASM) would target. One working example ships in-tree: `StatsExtension`.
//!
//! To write one: implement `Extension`, add it in `register_extensions`,
//! done — no other app code changes. See README "Extensions".

use northbound_core::model::{CalendarEvent, Message};

/// Read-only snapshot of app state handed to extensions each frame.
pub struct ExtensionContext<'a> {
    pub account_id: &'a str,
    pub folder: &'a str,
    pub messages: &'a [Message],
    pub selected_message: Option<&'a Message>,
    pub upcoming_events: &'a [CalendarEvent],
}

pub trait Extension {
    /// Stable unique id, e.g. "core.stats".
    fn id(&self) -> &str;
    /// Display name shown above the panel.
    fn name(&self) -> &str;
    /// Command ids this extension handles, shown as buttons.
    fn commands(&self) -> Vec<(&'static str, &'static str)> {
        Vec::new() // (id, label)
    }
    /// Execute a command; return a short status line to show the user.
    fn run_command(&mut self, _command: &str, _ctx: &ExtensionContext) -> Option<String> {
        None
    }
    /// Draw the extension's sidebar panel.
    fn panel(&mut self, ui: &mut egui::Ui, ctx: &ExtensionContext);
}

/// Registry: every extension the app ships. Add yours here.
pub fn register_extensions() -> Vec<Box<dyn Extension>> {
    vec![Box::new(StatsExtension::default())]
}

// ---------------------------------------------------------------------------
// Example extension: mailbox statistics + word count command.
// ---------------------------------------------------------------------------

#[derive(Default)]
pub struct StatsExtension {
    last_word_count: Option<(String, usize)>,
}

impl Extension for StatsExtension {
    fn id(&self) -> &str {
        "core.stats"
    }
    fn name(&self) -> &str {
        "Mailbox Stats"
    }
    fn commands(&self) -> Vec<(&'static str, &'static str)> {
        vec![("word-count", "Count words in selected message")]
    }
    fn run_command(&mut self, command: &str, ctx: &ExtensionContext) -> Option<String> {
        if command == "word-count" {
            if let Some(m) = ctx.selected_message {
                let n = m.body_text.split_whitespace().count();
                self.last_word_count = Some((m.subject.clone(), n));
                return Some(format!("{n} words in “{}”", m.subject));
            }
            return Some("No message selected.".to_string());
        }
        None
    }
    fn panel(&mut self, ui: &mut egui::Ui, ctx: &ExtensionContext) {
        let total = ctx.messages.len();
        let unread = ctx.messages.iter().filter(|m| !m.is_read).count();
        let flagged = ctx.messages.iter().filter(|m| m.is_flagged).count();
        ui.label(format!("{} messages in {}", total, ctx.folder));
        ui.label(format!("{unread} unread · {flagged} flagged"));
        ui.label(format!("{} upcoming events", ctx.upcoming_events.len()));
        if let Some((subject, n)) = &self.last_word_count {
            ui.separator();
            ui.label(format!("{n} words — {subject}"));
        }
    }
}
