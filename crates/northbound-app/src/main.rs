//! Northbound desktop app (egui/eframe, pure Rust, macOS-first).
//! Three-pane Outlook-style mail layout + unified calendar, animated
//! transitions, live theme switching, and extension panels.

mod extensions;
mod html_view;
mod theme;

use chrono::{DateTime, Duration, NaiveDate, NaiveTime, TimeZone, Utc};
use extensions::{Extension, ExtensionContext};
use northbound_core::model::*;
use northbound_core::Store;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(PartialEq, Clone, Copy)]
enum View {
    Mail,
    Calendar,
    Drafts,
    People,
    Settings,
}

enum FolderDialog {
    Create { parent: String, name: String },
    Rename { old: String, name: String },
    Delete { name: String },
}

/// Every MCP tool name (for the permissions screen). Classification comes
/// from northbound_core::permissions::classify — the same code the server
/// enforces with.
const ALL_TOOLS: &[&str] = &[
    "list_mailboxes", "list_folders", "list_messages", "search_messages", "read_message",
    "send_message", "mark_read", "create_folder", "rename_folder", "delete_folder", "move_message",
    "list_calendars", "list_events", "create_event", "respond_to_event", "delete_event", "get_freebusy",
    "get_focused_inbox", "get_other_inbox", "triage_message", "get_focus_rules", "set_focus_rules",
    "update_focus_rules", "learn_from_feedback", "bulk_triage", "get_daily_digest",
    "create_draft", "list_drafts", "get_draft", "update_draft", "approve_draft", "discard_draft",
    "list_vips", "is_vip", "add_vip", "remove_vip",
    "list_contacts", "search_contacts", "get_contact", "create_contact", "update_contact",
    "delete_contact", "merge_contacts", "list_contact_groups", "set_contact_vip",
    "list_signatures", "get_signature", "set_signature", "delete_signature",
    "get_app_settings", "set_theme",
];

#[derive(PartialEq, Clone, Copy)]
enum FocusTab {
    Focused,
    Other,
    All,
    Vip,
}

struct ComposeState {
    to: String,
    subject: String,
    body: String,
    /// true = edit HTML source (with live preview); false = plain text.
    html_mode: bool,
    opened_at: f64,
    /// Sending account (its signatures apply).
    account_id: String,
    /// Chosen signature name; "" = none. Pre-set to the account DEFAULT —
    /// signatures are automatic (Bob's rule): the default is appended to
    /// every new email; the user may switch or remove it while editing.
    sig_name: String,
}

struct NewEventState {
    title: String,
    calendar_id: String,
    date: String,
    start: String,
    end: String,
    location: String,
    invitees: String,
    teams: bool,
    opened_at: f64,
}

pub struct NorthboundApp {
    store: Arc<Store>,
    accounts: Vec<Account>,
    folders: Vec<Folder>,
    selected_account: String,
    selected_folder: String,
    messages: Vec<Message>,
    selected_message: Option<String>,
    search: String,
    view: View,
    themes: Vec<theme::Theme>,
    theme_idx: usize,
    sidebar_open: bool,
    compose: Option<ComposeState>,
    new_event: Option<NewEventState>,
    status: String,
    extensions: Vec<Box<dyn Extension>>,
    /// animation clock for the reading-pane transition
    pane_anim_start: f64,
    last_selected: Option<String>,
    cal_from: DateTime<Utc>,
    selected_event: Option<String>,
    calendar_filter: HashMap<String, bool>,
    focus_tab: FocusTab,
    rules_open: bool,
    rules_focus_senders: String,
    rules_focus_domains: String,
    rules_other_senders: String,
    rules_other_domains: String,
    rules_focus_keywords: String,
    rules_other_keywords: String,
    rules_other_if_automated: bool,
    rules_focus_if_flagged: bool,
    selected_draft: Option<String>,
    draft_to: String,
    draft_subject: String,
    draft_body: String,
    vip_email: String,
    vip_name: String,
    vip_set: std::collections::HashSet<String>,
    // ---- folder nav ----
    nav_collapsed: bool,
    folder_dialog: Option<FolderDialog>,
    // ---- people ----
    people_search: String,
    group_filter: String,
    selected_contact: Option<String>,
    c_name: String,
    c_emails: String,
    c_phones: String,
    c_org: String,
    c_groups: String,
    c_notes: String,
    merge_source: Option<String>,
    // ---- MCP permissions editor ----
    perm_map: northbound_core::permissions::PermissionMap,
    perm_client: String,
    perm_tool: String,
    // ---- signatures editor ----
    sig_account: String,
    sig_name_field: String,
    sig_html_field: String,
    sig_make_default: bool,
    // ---- settings document (Drive-backed) ----
    doc_path: std::path::PathBuf,
    doc_mtime: Option<std::time::SystemTime>,
    doc_last_check: f64,
    doc_warning: String,
}

fn db_path() -> std::path::PathBuf {
    if let Ok(p) = std::env::var("NORTHBOUND_DB") {
        return std::path::PathBuf::from(p);
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    #[cfg(target_os = "macos")]
    let base = format!("{home}/Library/Application Support/Northbound");
    #[cfg(not(target_os = "macos"))]
    let base = format!("{home}/.local/share/northbound");
    let dir = std::path::PathBuf::from(base);
    std::fs::create_dir_all(&dir).ok();
    dir.join("northbound.db")
}

impl NorthboundApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let store = Arc::new(Store::open(&db_path()).expect("open local store"));
        if store.is_empty().unwrap_or(false) {
            northbound_core::demo::seed_demo(&store).expect("seed demo data");
        }
        let themes = theme::load_themes();
        themes[0].apply(&cc.egui_ctx);
        let accounts = store.list_accounts().unwrap_or_default();
        let selected_account = accounts
            .first()
            .map(|a| a.id.clone())
            .unwrap_or_else(|| northbound_core::demo::DEMO_ACCOUNT.to_string());
        let mut app = Self {
            store,
            accounts,
            folders: Vec::new(),
            selected_account,
            selected_folder: "Inbox".into(),
            messages: Vec::new(),
            selected_message: None,
            search: String::new(),
            view: View::Mail,
            themes,
            theme_idx: 0,
            sidebar_open: true,
            compose: None,
            new_event: None,
            status: "Demo mailbox — no account configured. Add one via config (see README).".into(),
            extensions: extensions::register_extensions(),
            pane_anim_start: 0.0,
            last_selected: None,
            cal_from: Utc::now() - Duration::days(1),
            selected_event: None,
            calendar_filter: HashMap::new(),
            focus_tab: FocusTab::Focused,
            rules_open: false,
            rules_focus_senders: String::new(),
            rules_focus_domains: String::new(),
            rules_other_senders: String::new(),
            rules_other_domains: String::new(),
            rules_focus_keywords: String::new(),
            rules_other_keywords: String::new(),
            rules_other_if_automated: true,
            rules_focus_if_flagged: true,
            selected_draft: None,
            draft_to: String::new(),
            draft_subject: String::new(),
            draft_body: String::new(),
            vip_email: String::new(),
            vip_name: String::new(),
            vip_set: std::collections::HashSet::new(),
            nav_collapsed: false,
            folder_dialog: None,
            people_search: String::new(),
            group_filter: String::new(),
            selected_contact: None,
            c_name: String::new(),
            c_emails: String::new(),
            c_phones: String::new(),
            c_org: String::new(),
            c_groups: String::new(),
            c_notes: String::new(),
            merge_source: None,
            perm_map: Default::default(),
            perm_client: String::new(),
            perm_tool: String::new(),
            sig_account: String::new(),
            sig_name_field: String::new(),
            sig_html_field: String::new(),
            sig_make_default: false,
            doc_path: settings_doc_path(),
            doc_mtime: None,
            doc_last_check: 0.0,
            doc_warning: String::new(),
        };
        app.nav_collapsed = app
            .store
            .get_setting("nav_collapsed")
            .ok()
            .flatten()
            .map(|v| v == "true")
            .unwrap_or(false);
        app.load_perm_map();
        app.sig_account = app.selected_account.clone();
        // Adopt the Drive settings document if one exists (it wins over
        // local defaults — it is the settings source of truth).
        app.adopt_settings_doc();
        if let Some(name) = app.store.get_setting("theme").ok().flatten() {
            if let Some(idx) = app.themes.iter().position(|t| t.name == name) {
                app.theme_idx = idx;
                app.themes[idx].apply(&cc.egui_ctx);
            }
        }
        app.refresh_vips();
        app.refresh_folders();
        app.refresh_messages();
        app.load_rules_into_editor();
        app
    }

    fn load_perm_map(&mut self) {
        self.perm_map = self
            .store
            .get_setting("mcp_permissions")
            .ok()
            .flatten()
            .and_then(|j| serde_json::from_str(&j).ok())
            .unwrap_or_default();
    }

    fn save_perm_map(&mut self) {
        if let Ok(j) = serde_json::to_string(&self.perm_map) {
            let _ = self.store.set_setting("mcp_permissions", &j);
        }
        self.save_settings_doc();
    }

    /// Open the composer with the account's DEFAULT signature pre-selected —
    /// automatic, never asked (Bob's rule). The user can switch or remove
    /// it in the composer.
    fn open_compose(&mut self, now: f64) {
        let sig_name = self
            .store
            .default_signature(&self.selected_account)
            .ok()
            .flatten()
            .map(|s| s.name)
            .unwrap_or_default();
        self.compose = Some(ComposeState {
            to: String::new(),
            subject: String::new(),
            body: String::new(),
            html_mode: true,
            opened_at: now,
            account_id: self.selected_account.clone(),
            sig_name,
        });
    }

    fn refresh_vips(&mut self) {
        self.vip_set = self
            .store
            .list_vips()
            .unwrap_or_default()
            .iter()
            .map(|v| v.email.clone())
            .collect();
    }

    fn is_vip_sender(&self, m: &Message) -> bool {
        self.vip_set.contains(&northbound_core::focus::extract_email(&m.sender))
    }

    fn load_rules_into_editor(&mut self) {
        let r = self.store.get_focus_rules().unwrap_or_default();
        let join = |v: &[String]| v.join("\n");
        self.rules_focus_senders = join(&r.always_focus_senders);
        self.rules_focus_domains = join(&r.always_focus_domains);
        self.rules_other_senders = join(&r.always_other_senders);
        self.rules_other_domains = join(&r.always_other_domains);
        self.rules_focus_keywords = join(&r.focus_keywords);
        self.rules_other_keywords = join(&r.other_keywords);
        self.rules_other_if_automated = r.other_if_automated;
        self.rules_focus_if_flagged = r.focus_if_flagged;
    }

    fn save_rules_from_editor(&mut self) {
        // (body below runs first; doc write happens at the end via wrapper)
        self.save_rules_from_editor_inner();
        self.save_settings_doc();
    }

    fn save_rules_from_editor_inner(&mut self) {
        let split = |t: &str| {
            t.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect::<Vec<_>>()
        };
        let rules = northbound_core::focus::FocusRules {
            always_focus_senders: split(&self.rules_focus_senders),
            always_focus_domains: split(&self.rules_focus_domains),
            always_other_senders: split(&self.rules_other_senders),
            always_other_domains: split(&self.rules_other_domains),
            focus_keywords: split(&self.rules_focus_keywords),
            other_keywords: split(&self.rules_other_keywords),
            other_if_automated: self.rules_other_if_automated,
            focus_if_flagged: self.rules_focus_if_flagged,
        };
        let _ = self.store.save_focus_rules(&rules);
        self.status = "Focus rules saved.".into();
        self.refresh_messages();
    }

    fn refresh_folders(&mut self) {
        self.folders = self.store.list_folders(&self.selected_account).unwrap_or_default();
    }

    fn refresh_messages(&mut self) {
        let mut msgs = if self.search.trim().is_empty() {
            self.store
                .list_messages(&self.selected_account, &self.selected_folder, 200)
                .unwrap_or_default()
        } else {
            self.store.search_messages(self.search.trim(), 200).unwrap_or_default()
        };
        // Focused Inbox filtering applies to the Inbox (Focused is the default tab).
        if self.selected_folder == "Inbox" && self.search.trim().is_empty() {
            match self.focus_tab {
                FocusTab::All => {}
                FocusTab::Vip => msgs.retain(|m| self.is_vip_sender(m)),
                FocusTab::Focused | FocusTab::Other => {
                    let want = if self.focus_tab == FocusTab::Focused {
                        northbound_core::focus::Bucket::Focused
                    } else {
                        northbound_core::focus::Bucket::Other
                    };
                    let store = self.store.clone();
                    msgs.retain(|m| {
                        store.classify_message(m).map(|c| c.bucket == want).unwrap_or(true)
                    });
                }
            }
        }
        self.messages = msgs;
    }

    fn calendars(&self) -> Vec<Calendar> {
        self.store.list_calendars().unwrap_or_default()
    }

    fn events(&self) -> Vec<CalendarEvent> {
        let all = self
            .store
            .list_events(self.cal_from, self.cal_from + Duration::days(14))
            .unwrap_or_default();
        all.into_iter()
            .filter(|e| *self.calendar_filter.get(&e.calendar_id).unwrap_or(&true))
            .collect()
    }

    fn current_theme(&self) -> &theme::Theme {
        &self.themes[self.theme_idx]
    }
}

fn main() -> eframe::Result<()> {
    let icon = image::load_from_memory(include_bytes!("../../../assets/icon-256.png"))
        .map(|img| {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            egui::IconData { rgba: rgba.into_raw(), width: w, height: h }
        })
        .unwrap_or_default();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Northbound")
            .with_icon(icon)
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([900.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Northbound",
        options,
        Box::new(|cc| Ok(Box::new(NorthboundApp::new(cc)))),
    )
}

impl eframe::App for NorthboundApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = ctx.input(|i| i.time);
        let theme = self.current_theme().clone();

        // ---- top bar ------------------------------------------------------
        egui::TopBottomPanel::top("topbar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .button(if self.nav_collapsed { "▶" } else { "◀" })
                    .on_hover_text("Collapse / expand the folder navigation")
                    .clicked()
                {
                    self.nav_collapsed = !self.nav_collapsed;
                    let _ = self.store.set_setting("nav_collapsed", if self.nav_collapsed { "true" } else { "false" });
                    self.save_settings_doc();
                }
                ui.heading("Northbound");
                ui.separator();
                if ui.selectable_label(self.view == View::Mail, "✉  Mail").clicked() {
                    self.view = View::Mail;
                }
                if ui.selectable_label(self.view == View::Calendar, "📅  Calendar").clicked() {
                    self.view = View::Calendar;
                }
                let pending = self.store.count_drafts(Some(DraftStatus::Pending)).unwrap_or(0)
                    + self.store.count_drafts(Some(DraftStatus::Edited)).unwrap_or(0);
                if ui
                    .selectable_label(self.view == View::Drafts, format!("📝  Draft Queue ({pending})"))
                    .clicked()
                {
                    self.view = View::Drafts;
                }
                if ui.selectable_label(self.view == View::People, "👥  People").clicked() {
                    self.view = View::People;
                }
                if ui.selectable_label(self.view == View::Settings, "⚙  Settings").clicked() {
                    self.view = View::Settings;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // Live theme switching.
                    let mut new_idx = self.theme_idx;
                    egui::ComboBox::from_id_salt("theme-picker")
                        .selected_text(format!("Theme: {}", theme.name))
                        .show_ui(ui, |ui| {
                            for (i, t) in self.themes.iter().enumerate() {
                                ui.selectable_value(&mut new_idx, i, &t.name);
                            }
                        });
                    if new_idx != self.theme_idx {
                        self.theme_idx = new_idx;
                        self.themes[new_idx].apply(ctx);
                        let _ = self.store.set_setting("theme", &self.themes[new_idx].name);
                        self.save_settings_doc();
                    }
                    if ui.button("＋ New Message").clicked() {
                        self.open_compose(now);
                    }
                    if self.view == View::Calendar && ui.button("＋ New Event").clicked() {
                        let today = Utc::now().format("%Y-%m-%d").to_string();
                        self.new_event = Some(NewEventState {
                            title: String::new(),
                            calendar_id: self
                                .calendars()
                                .first()
                                .map(|c| c.id.clone())
                                .unwrap_or_default(),
                            date: today,
                            start: "10:00".into(),
                            end: "11:00".into(),
                            location: String::new(),
                            invitees: String::new(),
                            teams: false,
                            opened_at: now,
                        });
                    }
                });
            });
        });

        egui::TopBottomPanel::bottom("statusbar").show(ctx, |ui| {
            ui.label(egui::RichText::new(&self.status).color(theme::hex(&theme.muted_text)).small());
        });

        // Watch the Drive settings document: hand-edits are adopted.
        if now - self.doc_last_check > 1.0 {
            self.doc_last_check = now;
            let mtime = std::fs::metadata(&self.doc_path).and_then(|m| m.modified()).ok();
            if mtime.is_some() && mtime != self.doc_mtime {
                self.adopt_settings_doc();
                self.refresh_vips();
                self.refresh_messages();
                self.load_rules_into_editor();
                self.status = "Settings adopted from the Drive settings document.".into();
            }
        }

        match self.view {
            View::Mail => self.mail_view(ctx, now),
            View::Calendar => self.calendar_view(ctx, now),
            View::Drafts => self.drafts_view(ctx),
            View::People => self.people_view(ctx),
            View::Settings => self.settings_view(ctx),
        }

        self.compose_window(ctx, now);
        self.new_event_window(ctx, now);
        self.rules_window(ctx);
        self.folder_dialog_window(ctx);
    }
}

impl NorthboundApp {
    // ---- mail -------------------------------------------------------------
    fn mail_view(&mut self, ctx: &egui::Context, now: f64) {
        let theme = self.current_theme().clone();

        // Folder navigation: collapsible to an icon rail (state persisted),
        // full folder tree with nested paths + unread counts, smart views,
        // context-menu folder management, and drag-and-drop targets.
        let nav_t = ctx.animate_bool(egui::Id::new("nav"), !self.nav_collapsed);
        let nav_w = 54.0 + (226.0 - 54.0) * nav_t;
        egui::SidePanel::left("folders")
            .resizable(false)
            .exact_width(nav_w)
            .show(ctx, |ui| {
                if self.nav_collapsed {
                    // ---- icon rail ----
                    let inbox_unread = self
                        .folders
                        .iter()
                        .find(|f| f.name == "Inbox")
                        .map(|f| f.unread)
                        .unwrap_or(0);
                    let rail: Vec<(&str, &str, String)> = vec![
                        ("📥", "Inbox", if inbox_unread > 0 { inbox_unread.to_string() } else { String::new() }),
                        ("◎", "Focused (Inbox)", String::new()),
                        ("○", "Other (Inbox)", String::new()),
                        ("★", "VIP (Inbox)", String::new()),
                        ("🗎", "Drafts", String::new()),
                        ("➤", "Sent", String::new()),
                        ("🗄", "Archive", String::new()),
                        ("🗑", "Trash", String::new()),
                    ];
                    for (icon, tip, badge) in rail {
                        let resp = ui
                            .add(egui::Button::new(egui::RichText::new(icon).size(17.0)).frame(false))
                            .on_hover_text(tip);
                        if !badge.is_empty() {
                            ui.label(egui::RichText::new(badge).small().strong());
                        }
                        if resp.clicked() {
                            match tip {
                                "Focused (Inbox)" => {
                                    self.selected_folder = "Inbox".into();
                                    self.focus_tab = FocusTab::Focused;
                                }
                                "Other (Inbox)" => {
                                    self.selected_folder = "Inbox".into();
                                    self.focus_tab = FocusTab::Other;
                                }
                                "VIP (Inbox)" => {
                                    self.selected_folder = "Inbox".into();
                                    self.focus_tab = FocusTab::Vip;
                                }
                                "Inbox" => self.selected_folder = "Inbox".into(),
                                "Drafts" => self.selected_folder = "Drafts".into(),
                                "Sent" => self.selected_folder = "Sent".into(),
                                "Archive" => self.selected_folder = "Archive".into(),
                                "Trash" => self.selected_folder = "Trash".into(),
                                _ => {}
                            }
                            self.selected_message = None;
                            self.refresh_messages();
                        }
                    }
                    return;
                }
                // ---- expanded tree ----
                ui.heading("Folders");
                for account in &self.accounts {
                    ui.label(
                        egui::RichText::new(&account.display_name)
                            .color(theme::hex(&theme.muted_text))
                            .small(),
                    );
                }
                ui.label(egui::RichText::new("Smart views").strong().small());
                for (label, tab) in [
                    ("◎ Focused", FocusTab::Focused),
                    ("○ Other", FocusTab::Other),
                    ("★ VIP", FocusTab::Vip),
                ] {
                    let selected = self.selected_folder == "Inbox" && self.focus_tab == tab;
                    if ui.selectable_label(selected, label).clicked() {
                        self.selected_folder = "Inbox".into();
                        self.focus_tab = tab;
                        self.selected_message = None;
                        self.refresh_messages();
                    }
                }
                ui.separator();
                // Flatten the tree (fully expanded in v1) with depths.
                let tree = northbound_core::folders::folder_tree(&self.folders);
                fn flatten(
                    nodes: &[northbound_core::folders::FolderNode],
                    depth: usize,
                    out: &mut Vec<(String, String, usize, u32, u32)>,
                ) {
                    for n in nodes {
                        out.push((n.path.clone(), n.name.clone(), depth, n.total, n.unread));
                        flatten(&n.children, depth + 1, out);
                    }
                }
                let mut rows = Vec::new();
                flatten(&tree, 0, &mut rows);
                let mut dialog: Option<FolderDialog> = None;
                let mut move_msg: Option<(String, String)> = None;
                egui::ScrollArea::vertical().id_salt("folder-tree").max_height(300.0).show(ui, |ui| {
                    for (path, leaf, depth, _total, unread) in &rows {
                        let indent = "    ".repeat(*depth);
                        let label = if *unread > 0 {
                            format!("{indent}{leaf}  ({unread})")
                        } else {
                            format!("{indent}{leaf}")
                        };
                        let selected = &self.selected_folder == path;
                        let resp = ui.selectable_label(selected, label);
                        if let Some(payload) = resp.dnd_release_payload::<String>() {
                            move_msg = Some((payload.to_string(), path.clone()));
                        }
                        if resp.clicked() {
                            self.selected_folder = path.clone();
                            self.selected_message = None;
                            self.refresh_messages();
                        }
                        let p = path.clone();
                        resp.context_menu(|ui| {
                            if ui.button("New subfolder…").clicked() {
                                dialog = Some(FolderDialog::Create { parent: p.clone(), name: String::new() });
                                ui.close_menu();
                            }
                            if !northbound_core::folders::is_system_folder(&p) {
                                if ui.button("Rename…").clicked() {
                                    dialog = Some(FolderDialog::Rename {
                                        old: p.clone(),
                                        name: p.rsplit('/').next().unwrap_or(&p).to_string(),
                                    });
                                    ui.close_menu();
                                }
                                if ui.button("Delete…").clicked() {
                                    dialog = Some(FolderDialog::Delete { name: p.clone() });
                                    ui.close_menu();
                                }
                            }
                        });
                    }
                });
                if ui.small_button("＋ New folder").clicked() {
                    dialog = Some(FolderDialog::Create { parent: String::new(), name: String::new() });
                }
                if let Some(d) = dialog {
                    self.folder_dialog = Some(d);
                }
                if let Some((msg_id, dest)) = move_msg {
                    if self.store.move_message(&msg_id, &dest).unwrap_or(false) {
                        self.status = format!("Message moved to {dest}.");
                        self.refresh_folders();
                        self.refresh_messages();
                    }
                }
                ui.separator();
                // Extension panels live in the sidebar stack.
                let events = self.events();
                let selected = self
                    .selected_message
                    .as_ref()
                    .and_then(|id| self.messages.iter().find(|m| &m.id == id));
                let ext_ctx = ExtensionContext {
                    account_id: &self.selected_account,
                    folder: &self.selected_folder,
                    messages: &self.messages,
                    selected_message: selected,
                    upcoming_events: &events,
                };
                let mut status: Option<String> = None;
                for ext in &mut self.extensions {
                    ui.separator();
                    ui.label(egui::RichText::new(ext.name()).strong());
                    ext.panel(ui, &ext_ctx);
                    for (cmd, label) in ext.commands() {
                        if ui.small_button(label).clicked() {
                            status = ext.run_command(cmd, &ext_ctx);
                        }
                    }
                }
                if let Some(s) = status {
                    self.status = s;
                }
            });

        // Message list.
        egui::SidePanel::left("messages")
            .resizable(true)
            .default_width(330.0)
            .width_range(240.0..=520.0)
            .show(ctx, |ui| {
                if self.selected_folder == "Inbox" {
                    ui.horizontal(|ui| {
                        for (tab, label) in [
                            (FocusTab::Focused, "Focused"),
                            (FocusTab::Other, "Other"),
                            (FocusTab::All, "All"),
                            (FocusTab::Vip, "★ VIP"),
                        ] {
                            if ui.selectable_label(self.focus_tab == tab, label).clicked() {
                                self.focus_tab = tab;
                                self.selected_message = None;
                                self.refresh_messages();
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Focus rules…").clicked() {
                                self.load_rules_into_editor();
                                self.rules_open = true;
                            }
                        });
                    });
                    ui.separator();
                }
                ui.horizontal(|ui| {
                    ui.label("🔎");
                    if ui
                        .add(egui::TextEdit::singleline(&mut self.search).hint_text("Search mail"))
                        .changed()
                    {
                        self.refresh_messages();
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let messages = self.messages.clone();
                    for m in &messages {
                        let selected = self.selected_message.as_deref() == Some(m.id.as_str());
                        let mut title = egui::RichText::new(&m.subject);
                        let mut sender = egui::RichText::new(&m.sender)
                            .color(theme::hex(&theme.muted_text))
                            .small();
                        if !m.is_read {
                            title = title.strong();
                            sender = sender.strong().color(theme::hex(&theme.text));
                        }
                        let resp = ui
                            .scope(|ui| {
                                if selected {
                                    ui.visuals_mut().selection.bg_fill = theme::hex(&theme.selection);
                                }
                                // Drag source: drop onto a folder in the nav
                                // to move the message there.
                                ui.dnd_drag_source(
                                    egui::Id::new(("msg-drag", m.id.as_str())),
                                    m.id.clone(),
                                    |ui| {
                                        ui.selectable_label(
                                            selected,
                                            format!(
                                                "{}{}{}\n{}\n{}",
                                                if !m.is_read { "● " } else { "" },
                                                if self.is_vip_sender(m) { "★ " } else { "" },
                                                m.subject,
                                                m.sender,
                                                m.snippet(60)
                                            ),
                                        )
                                    },
                                )
                                .inner
                            })
                            .inner;
                        let _ = (title, sender);
                        if resp.clicked() {
                            self.selected_message = Some(m.id.clone());
                            self.pane_anim_start = now;
                            if !m.is_read {
                                let _ = self.store.set_message_read(&m.id, true);
                                self.refresh_folders();
                                self.refresh_messages();
                            }
                        }
                    }
                });
            });

        // Reading pane (slides/fades in on selection change).
        egui::CentralPanel::default().show(ctx, |ui| {
            let selected = self
                .selected_message
                .clone()
                .and_then(|id| self.store.get_message(&id).ok().flatten());
            match selected {
                None => {
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            egui::RichText::new("Select a message")
                                .color(theme::hex(&theme.muted_text)),
                        );
                    });
                }
                Some(m) => {
                    if self.last_selected.as_deref() != Some(m.id.as_str()) {
                        self.last_selected = Some(m.id.clone());
                        self.pane_anim_start = now;
                    }
                    let t = ((now - self.pane_anim_start) / 0.28).clamp(0.0, 1.0) as f32;
                    if t < 1.0 {
                        ctx.request_repaint();
                    }
                    ui.set_opacity(t);
                    ui.add_space((1.0 - t) * 14.0);
                    ui.horizontal(|ui| {
                        ui.heading(&m.subject);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let flag_label = if m.is_flagged { "⚑ Flagged" } else { "⚑ Flag" };
                            if ui.button(flag_label).clicked() {
                                let _ = self.store.set_message_flagged(&m.id, !m.is_flagged);
                                self.refresh_messages();
                            }
                            if ui.button("Mark unread").clicked() {
                                let _ = self.store.set_message_read(&m.id, false);
                                self.refresh_folders();
                                self.refresh_messages();
                            }
                        });
                    });
                    ui.label(
                        egui::RichText::new(format!(
                            "From: {}   ·   {}",
                            m.sender,
                            m.date.format("%a %b %e, %Y %H:%M")
                        ))
                        .color(theme::hex(&theme.muted_text))
                        .small(),
                    );
                    if let Ok(c) = self.store.classify_message(&m) {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} — {}",
                                    if c.bucket == northbound_core::focus::Bucket::Focused { "Focused" } else { "Other" },
                                    c.reason
                                ))
                                .color(theme::hex(&theme.muted_text))
                                .small(),
                            );
                            if c.bucket == northbound_core::focus::Bucket::Focused {
                                if ui.small_button("Move to Other").clicked() {
                                    let _ = self.store.learn_from_feedback(&m.id, northbound_core::focus::Bucket::Other, "manual");
                                    self.refresh_messages();
                                }
                            } else if ui.small_button("Move to Focused").clicked() {
                                let _ = self.store.learn_from_feedback(&m.id, northbound_core::focus::Bucket::Focused, "manual");
                                self.refresh_messages();
                            }
                            let sender_email = northbound_core::focus::extract_email(&m.sender);
                            if self.vip_set.contains(&sender_email) {
                                if ui.small_button("★ VIP (remove)").clicked() {
                                    let _ = self.store.remove_vip(&sender_email);
                                    self.refresh_vips();
                                    self.refresh_messages();
                                }
                            } else if ui.small_button("☆ Make VIP").clicked() {
                                let _ = self.store.add_vip(&sender_email, None, "user");
                                self.refresh_vips();
                                self.refresh_messages();
                                self.status = format!("{sender_email} is now a VIP — their mail always lands in Focused.");
                            }
                        });
                    }
                    ui.separator();
                    egui::ScrollArea::vertical().show(ui, |ui| match &m.body_html {
                        Some(html) => {
                            let blocks = northbound_core::html::html_to_blocks(html);
                            html_view::render_blocks(ui, &blocks, &theme);
                        }
                        None => {
                            ui.label(&m.body_text);
                        }
                    });
                }
            }
        });
    }

    // ---- calendar -----------------------------------------------------------
    fn calendar_view(&mut self, ctx: &egui::Context, _now: f64) {
        let theme = self.current_theme().clone();
        let calendars = self.calendars();
        egui::SidePanel::left("calendars")
            .resizable(false)
            .exact_width(230.0)
            .show(ctx, |ui| {
                ui.heading("Calendars");
                for c in &calendars {
                    let mut on = *self.calendar_filter.get(&c.id).unwrap_or(&true);
                    let color = theme::hex(&c.color);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("■").color(color));
                        if ui.checkbox(&mut on, &c.name).changed() {
                            self.calendar_filter.insert(c.id.clone(), on);
                        }
                    });
                    ui.label(
                        egui::RichText::new(match c.source {
                            CalendarSource::Google => "Google Calendar",
                            CalendarSource::Microsoft365 => "Microsoft 365",
                            CalendarSource::Local => "Local",
                        })
                        .color(theme::hex(&theme.muted_text))
                        .small(),
                    );
                }
                ui.separator();
                ui.label(
                    egui::RichText::new("Free/busy is computed across all visible calendars.")
                        .color(theme::hex(&theme.muted_text))
                        .small(),
                );
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("Next 14 days — unified");
            ui.separator();
            let events = self.events();
            let cal_names: HashMap<String, (String, String)> = calendars
                .iter()
                .map(|c| (c.id.clone(), (c.name.clone(), c.color.clone())))
                .collect();
            egui::ScrollArea::vertical().show(ui, |ui| {
                let mut current_day = String::new();
                for e in &events {
                    let day = e.start.format("%A, %B %e").to_string();
                    if day != current_day {
                        current_day = day.clone();
                        ui.add_space(8.0);
                        ui.label(egui::RichText::new(&day).strong());
                    }
                    let (cal_name, cal_color) = cal_names
                        .get(&e.calendar_id)
                        .cloned()
                        .unwrap_or_default();
                    let selected = self.selected_event.as_deref() == Some(e.id.as_str());
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("■").color(theme::hex(&cal_color)));
                        ui.label(format!("{}–{}", e.start.format("%H:%M"), e.end.format("%H:%M")));
                        if ui.selectable_label(selected, &e.title).clicked() {
                            self.selected_event = Some(e.id.clone());
                        }
                        if e.is_online_meeting {
                            ui.label(egui::RichText::new("Teams").color(theme::hex(&theme.accent)).small());
                        }
                        ui.label(egui::RichText::new(cal_name).color(theme::hex(&theme.muted_text)).small());
                    });
                    if selected {
                        ui.indent("event-detail", |ui| {
                            if let Some(loc) = &e.location {
                                ui.label(format!("📍 {loc}"));
                            }
                            if let Some(desc) = &e.description {
                                ui.label(desc);
                            }
                            if !e.attendees.is_empty() {
                                ui.label(format!(
                                    "Attendees: {}",
                                    e.attendees
                                        .iter()
                                        .map(|a| a.email.clone())
                                        .collect::<Vec<_>>()
                                        .join(", ")
                                ));
                            }
                            ui.horizontal(|ui| {
                                if e.is_online_meeting {
                                    if let Some(url) = &e.teams_join_url {
                                        if ui.button("▶ Join Teams meeting").clicked() {
                                            ctx.open_url(egui::OpenUrl::new_tab(url.clone()));
                                        }
                                    }
                                }
                                if e.my_response == ResponseStatus::NeedsAction {
                                    if ui.button("✓ Accept").clicked() {
                                        let _ = self.store.set_event_response(&e.id, ResponseStatus::Accepted);
                                        self.status = format!("Accepted: {}", e.title);
                                    }
                                    if ui.button("? Tentative").clicked() {
                                        let _ = self.store.set_event_response(&e.id, ResponseStatus::Tentative);
                                    }
                                    if ui.button("✗ Decline").clicked() {
                                        let _ = self.store.set_event_response(&e.id, ResponseStatus::Declined);
                                        self.status = format!("Declined: {}", e.title);
                                    }
                                } else {
                                    ui.label(
                                        egui::RichText::new(format!("Your response: {:?}", e.my_response))
                                            .color(theme::hex(&theme.muted_text))
                                            .small(),
                                    );
                                }
                                if ui.button("🗑 Delete").clicked() {
                                    let _ = self.store.delete_event(&e.id);
                                    self.selected_event = None;
                                }
                            });
                        });
                    }
                }
                if events.is_empty() {
                    ui.label("No events in this window.");
                }
            });
        });
    }

    // ---- compose ------------------------------------------------------------
    fn compose_window(&mut self, ctx: &egui::Context, now: f64) {
        let Some(mut state) = self.compose.take() else { return };
        let theme = self.current_theme().clone();
        let mut open = true;
        let mut close_clicked = false;
        let mut sent = false;
        // Animated open: fade + rise over ~0.25s.
        let t = ((now - state.opened_at) / 0.25).clamp(0.0, 1.0) as f32;
        if t < 1.0 {
            ctx.request_repaint();
        }
        egui::Window::new("New Message")
            .open(&mut open)
            .resizable(true)
            .default_width(560.0)
            .default_pos(egui::pos2(360.0, 90.0 + (1.0 - t) * 26.0))
            .show(ctx, |ui| {
                ui.set_opacity(t);
                ui.horizontal(|ui| {
                    ui.label("To:");
                    ui.add(egui::TextEdit::singleline(&mut state.to).desired_width(f32::INFINITY));
                });
                ui.horizontal(|ui| {
                    ui.label("Subject:");
                    ui.add(egui::TextEdit::singleline(&mut state.subject).desired_width(f32::INFINITY));
                });
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut state.html_mode, true, "HTML");
                    ui.selectable_value(&mut state.html_mode, false, "Plain text");
                    ui.label(
                        egui::RichText::new(if state.html_mode {
                            "Editing HTML — live preview below"
                        } else {
                            "Plain text (sent as text, converted to simple HTML too)"
                        })
                        .color(theme::hex(&theme.muted_text))
                        .small(),
                    );
                });
                // Signature picker: the account default is pre-selected
                // automatically (never asked); the user may switch or remove.
                {
                    let sigs = self.store.list_signatures(Some(&state.account_id)).unwrap_or_default();
                    ui.horizontal(|ui| {
                        ui.label("Signature:");
                        egui::ComboBox::from_id_salt("compose-sig")
                            .selected_text(if state.sig_name.is_empty() { "None".to_string() } else { state.sig_name.clone() })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut state.sig_name, String::new(), "None");
                                for sig in &sigs {
                                    let label = if sig.is_default {
                                        format!("{} (default)", sig.name)
                                    } else {
                                        sig.name.clone()
                                    };
                                    ui.selectable_value(&mut state.sig_name, sig.name.clone(), label);
                                }
                            });
                        ui.label(
                            egui::RichText::new("auto-appended on send")
                                .color(theme::hex(&theme.muted_text))
                                .small(),
                        );
                    });
                }
                if state.html_mode {
                    // HTML formatting toolbar (operates on the source at the
                    // cursor / around the selection).
                    ui.horizontal_wrapped(|ui| {
                        let mut wrap: Option<(&str, &str, &str)> = None;
                        let mut insert: Option<&str> = None;
                        if ui.small_button("B").on_hover_text("Bold").clicked() { wrap = Some(("<strong>", "</strong>", "bold text")); }
                        if ui.small_button("I").on_hover_text("Italic").clicked() { wrap = Some(("<em>", "</em>", "italic text")); }
                        if ui.small_button("U").on_hover_text("Underline").clicked() { wrap = Some(("<u>", "</u>", "underlined")); }
                        if ui.small_button("🔗 Link").clicked() { wrap = Some(("<a href=\"https://\">", "</a>", "link text")); }
                        if ui.small_button("H2").clicked() { wrap = Some(("<h2>", "</h2>", "Heading")); }
                        if ui.small_button("❝ Quote").clicked() { wrap = Some(("<blockquote>", "</blockquote>", "quoted text")); }
                        if ui.small_button("• List").clicked() { insert = Some("<ul>\n<li>item</li>\n<li>item</li>\n</ul>"); }
                        if ui.small_button("▦ Table").clicked() { insert = Some("<table><tr><th>Header</th><th>Header</th></tr><tr><td>cell</td><td>cell</td></tr></table>"); }
                        if ui.small_button("🖼 Image").clicked() { insert = Some("<img src=\"https://\" alt=\"image description\">"); }
                        if let Some((b, a, ph)) = wrap {
                            fmt_wrap(ctx, &mut state.body, b, a, ph);
                        }
                        if let Some(ins) = insert {
                            fmt_insert(ctx, &mut state.body, ins);
                        }
                    });
                }
                ui.add(
                    egui::TextEdit::multiline(&mut state.body)
                        .id(egui::Id::new("compose-body"))
                        .desired_rows(10)
                        .desired_width(f32::INFINITY)
                        .code_editor(),
                );
                if state.html_mode {
                    ui.separator();
                    ui.label(egui::RichText::new("Preview").strong());
                    let mut preview_src = state.body.clone();
                    if !state.sig_name.is_empty() {
                        if let Ok(Some(sig)) = self.store.get_signature(&state.account_id, &state.sig_name) {
                            preview_src.push_str(&format!("<div>{}</div>", sig.html));
                        }
                    }
                    let blocks = northbound_core::html::html_to_blocks(&preview_src);
                    html_view::render_blocks(ui, &blocks, &theme);
                }
                ui.horizontal(|ui| {
                    if ui.button("Send").clicked() {
                        sent = true;
                    }
                    if ui.button("Discard").clicked() {
                        close_clicked = true;
                    }
                });
            });
        if sent {
            let (mut body_text, mut body_html) = if state.html_mode {
                (northbound_core::html::html_to_text(&state.body), Some(state.body.clone()))
            } else {
                (state.body.clone(), Some(northbound_core::html::text_to_html(&state.body)))
            };
            // Signature rule: the chosen signature (default pre-selected) is
            // appended to EVERY send — plain-text fallback part included.
            if !state.sig_name.is_empty() {
                if let Ok(Some(sig)) = self.store.get_signature(&state.account_id, &state.sig_name) {
                    if let Some(h) = &mut body_html {
                        if !h.contains(&sig.html) {
                            h.push_str(&format!("<div class=\"northbound-signature\">{}</div>", sig.html));
                        }
                    }
                    let sig_text = northbound_core::html::html_to_text(&sig.html);
                    if !sig_text.trim().is_empty() && !body_text.contains(sig_text.trim()) {
                        body_text = format!("{body_text}\n\n{}", sig_text.trim());
                    }
                }
            }
            let m = Message {
                id: format!("local-sent-{}", Utc::now().timestamp_millis()),
                account_id: self.selected_account.clone(),
                folder: "Sent".into(),
                remote_id: None,
                sender: "you@example.com".into(),
                recipients: state
                    .to
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect(),
                subject: state.subject.clone(),
                date: Utc::now(),
                body_text,
                body_html,
                is_read: true,
                is_flagged: false,
                has_attachments: false,
            };
            let _ = self.store.upsert_message(&m);
            self.status =
                "Filed to local Sent (demo mode — wire a provider in config to transmit).".into();
            self.refresh_folders();
            open = false;
        }
        if close_clicked {
            open = false;
        }
        if open {
            self.compose = Some(state);
        }
    }

    // ---- new event ------------------------------------------------------------
    fn new_event_window(&mut self, ctx: &egui::Context, now: f64) {
        let Some(mut state) = self.new_event.take() else { return };
        let mut open = true;
        let mut close_clicked = false;
        let mut create = false;
        let calendars = self.calendars();
        let t = ((now - state.opened_at) / 0.25).clamp(0.0, 1.0) as f32;
        if t < 1.0 {
            ctx.request_repaint();
        }
        // Free/busy: conflicts across the unified view for the chosen slot.
        let slot = parse_slot(&state.date, &state.start, &state.end);
        let conflicts: Vec<String> = match slot {
            Some((s, e)) => self
                .store
                .list_events(s, e)
                .unwrap_or_default()
                .iter()
                .filter(|ev| ev.start < e && ev.end > s)
                .map(|ev| ev.title.clone())
                .collect(),
            None => Vec::new(),
        };
        let selected_cal_source = calendars
            .iter()
            .find(|c| c.id == state.calendar_id)
            .map(|c| c.source);
        egui::Window::new("New Event")
            .open(&mut open)
            .resizable(false)
            .default_width(440.0)
            .default_pos(egui::pos2(420.0, 110.0 + (1.0 - t) * 26.0))
            .show(ctx, |ui| {
                ui.set_opacity(t);
                ui.horizontal(|ui| {
                    ui.label("Title:");
                    ui.add(egui::TextEdit::singleline(&mut state.title).desired_width(f32::INFINITY));
                });
                ui.horizontal(|ui| {
                    ui.label("Calendar:");
                    egui::ComboBox::from_id_salt("new-event-cal")
                        .selected_text(
                            calendars
                                .iter()
                                .find(|c| c.id == state.calendar_id)
                                .map(|c| c.name.clone())
                                .unwrap_or_default(),
                        )
                        .show_ui(ui, |ui| {
                            for c in &calendars {
                                ui.selectable_value(&mut state.calendar_id, c.id.clone(), &c.name);
                            }
                        });
                });
                ui.horizontal(|ui| {
                    ui.label("Date (YYYY-MM-DD):");
                    ui.add(egui::TextEdit::singleline(&mut state.date).desired_width(110.0));
                    ui.label("Start:");
                    ui.add(egui::TextEdit::singleline(&mut state.start).desired_width(60.0));
                    ui.label("End:");
                    ui.add(egui::TextEdit::singleline(&mut state.end).desired_width(60.0));
                });
                ui.horizontal(|ui| {
                    ui.label("Location:");
                    ui.add(egui::TextEdit::singleline(&mut state.location).desired_width(f32::INFINITY));
                });
                ui.horizontal(|ui| {
                    ui.label("Invite (comma emails):");
                    ui.add(egui::TextEdit::singleline(&mut state.invitees).desired_width(f32::INFINITY));
                });
                if selected_cal_source == Some(CalendarSource::Microsoft365) {
                    ui.checkbox(&mut state.teams, "Make this a Teams meeting (onlineMeeting on the M365 event)");
                }
                if !conflicts.is_empty() {
                    ui.label(
                        egui::RichText::new(format!("⚠ Busy: overlaps {}", conflicts.join(", ")))
                            .color(theme::hex(&self.current_theme().warning)),
                    );
                }
                ui.horizontal(|ui| {
                    if ui.button("Create").clicked() {
                        create = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close_clicked = true;
                    }
                });
            });
        if create {
            if let Some((s, e)) = slot {
                let ev = CalendarEvent {
                    id: format!("local-ev-{}", Utc::now().timestamp_millis()),
                    calendar_id: state.calendar_id.clone(),
                    title: state.title.clone(),
                    start: s,
                    end: e,
                    all_day: false,
                    location: if state.location.is_empty() { None } else { Some(state.location.clone()) },
                    description: None,
                    organizer: None,
                    attendees: state
                        .invitees
                        .split(',')
                        .map(|x| x.trim().to_string())
                        .filter(|x| !x.is_empty())
                        .map(|email| Attendee { email, name: None, response: ResponseStatus::NeedsAction })
                        .collect(),
                    my_response: ResponseStatus::Organizer,
                    teams_join_url: None, // minted by Graph on sync for M365 events
                    is_online_meeting: state.teams,
                };
                let _ = self.store.upsert_event(&ev);
                self.status = format!("Event created: {}", ev.title);
                open = false;
            } else {
                self.status = "Could not parse date/time — use YYYY-MM-DD and HH:MM.".into();
            }
        }
        if close_clicked {
            open = false;
        }
        if open {
            self.new_event = Some(state);
        }
    }
}

impl NorthboundApp {
    // ---- Focus rules editor -------------------------------------------------
    fn rules_window(&mut self, ctx: &egui::Context) {
        if !self.rules_open {
            return;
        }
        let mut open = true;
        let mut close_clicked = false;
        let mut save = false;
        egui::Window::new("Focused Inbox Rules")
            .open(&mut open)
            .resizable(true)
            .default_width(520.0)
            .show(ctx, |ui| {
                ui.label("One entry per line. These are the same rules AI agents read and edit over MCP (get_focus_rules / set_focus_rules). VIP mail always lands in Focused regardless of these rules.");
                let field = |ui: &mut egui::Ui, label: &str, text: &mut String| {
                    ui.label(egui::RichText::new(label).strong());
                    ui.add(egui::TextEdit::multiline(text).desired_rows(2).desired_width(f32::INFINITY));
                };
                egui::ScrollArea::vertical().max_height(430.0).show(ui, |ui| {
                    field(ui, "Always Focused — senders", &mut self.rules_focus_senders);
                    field(ui, "Always Focused — domains", &mut self.rules_focus_domains);
                    field(ui, "Always Other — senders", &mut self.rules_other_senders);
                    field(ui, "Always Other — domains", &mut self.rules_other_domains);
                    field(ui, "Focused keywords", &mut self.rules_focus_keywords);
                    field(ui, "Other keywords", &mut self.rules_other_keywords);
                    ui.checkbox(&mut self.rules_other_if_automated, "Send automated/bulk senders (no-reply, newsletters…) to Other");
                    ui.checkbox(&mut self.rules_focus_if_flagged, "Flagged mail is always Focused");
                });
                ui.horizontal(|ui| {
                    if ui.button("Save rules").clicked() {
                        save = true;
                    }
                    if ui.button("Close").clicked() {
                        close_clicked = true;
                    }
                });
            });
        if save {
            self.save_rules_from_editor();
        }
        if close_clicked {
            open = false;
        }
        self.rules_open = open;
    }

    // ---- AI Draft Queue -------------------------------------------------------
    fn drafts_view(&mut self, ctx: &egui::Context) {
        let theme = self.current_theme().clone();
        let drafts = self.store.list_drafts(None).unwrap_or_default();
        egui::SidePanel::left("draft-queue")
            .resizable(true)
            .default_width(360.0)
            .width_range(280.0..=560.0)
            .show(ctx, |ui| {
                ui.heading("AI Draft Queue");
                ui.label(
                    egui::RichText::new("Agents draft. You review, edit, and send. Nothing here is sent without your click.")
                        .color(theme::hex(&theme.muted_text))
                        .small(),
                );
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for d in &drafts {
                        let selected = self.selected_draft.as_deref() == Some(d.id.as_str());
                        let status = format!("{:?}", d.status).to_lowercase();
                        let label = format!(
                            "{}\nby {} · v{} · {}\n{}",
                            d.subject,
                            d.created_by,
                            d.version,
                            status,
                            d.to.join(", ")
                        );
                        if ui.selectable_label(selected, label).clicked() {
                            self.selected_draft = Some(d.id.clone());
                            self.draft_to = d.to.join(", ");
                            self.draft_subject = d.subject.clone();
                            self.draft_body = d.body_text.clone();
                        }
                    }
                    if drafts.is_empty() {
                        ui.label("Queue is empty. An AI agent can add drafts with the MCP create_draft tool.");
                    }
                });
            });
        egui::CentralPanel::default().show(ctx, |ui| {
            let Some(id) = self.selected_draft.clone() else {
                ui.centered_and_justified(|ui| ui.label("Select a draft to review"));
                return;
            };
            let Some(d) = self.store.get_draft(&id).ok().flatten() else {
                ui.label("Draft no longer exists.");
                return;
            };
            ui.heading("Review draft");
            ui.label(
                egui::RichText::new(format!(
                    "Drafted by {} · status {:?} · version {} · created {}",
                    d.created_by,
                    d.status,
                    d.version,
                    d.created_at.format("%b %e %H:%M")
                ))
                .color(theme::hex(&theme.muted_text))
                .small(),
            );
            if let Some(rid) = &d.reply_to_message_id {
                if let Some(orig) = self.store.get_message(rid).ok().flatten() {
                    ui.label(format!("↩ In reply to: {} — {}", orig.sender, orig.subject));
                }
            }
            ui.horizontal(|ui| {
                ui.label("To:");
                ui.add(egui::TextEdit::singleline(&mut self.draft_to).desired_width(f32::INFINITY));
            });
            ui.horizontal(|ui| {
                ui.label("Subject:");
                ui.add(egui::TextEdit::singleline(&mut self.draft_subject).desired_width(f32::INFINITY));
            });
            ui.add(egui::TextEdit::multiline(&mut self.draft_body).desired_rows(9).desired_width(f32::INFINITY));
            let editable = d.status != DraftStatus::Sent && d.status != DraftStatus::Discarded;
            ui.horizontal(|ui| {
                if editable {
                    if ui.button("💾 Save edit (new version)").clicked() {
                        let to: Vec<String> = self.draft_to.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
                        let _ = self.store.update_draft(&id, Some(to), Some(self.draft_subject.clone()), Some(self.draft_body.clone()), None, "user");
                        self.status = "Draft edit saved as a new version.".into();
                    }
                    if ui.button("✓ Approve & Send").clicked() {
                        // THE send gate: only reachable here, in the UI, by the user.
                        let m = Message {
                            id: format!("sent-from-draft-{}", Utc::now().timestamp_millis()),
                            account_id: d.account_id.clone(),
                            folder: "Sent".into(),
                            remote_id: None,
                            sender: "you@example.com".into(),
                            recipients: d.to.clone(),
                            subject: self.draft_subject.clone(),
                            date: Utc::now(),
                            body_text: self.draft_body.clone(),
                            body_html: d.body_html.clone(),
                            is_read: true,
                            is_flagged: false,
                            has_attachments: false,
                        };
                        let _ = self.store.upsert_message(&m);
                        let _ = self.store.set_draft_status(&id, DraftStatus::Sent);
                        self.status = "Draft approved by you and filed to Sent (demo mode: local only — provider send is wired per account config).".into();
                    }
                    if ui.button("🗑 Discard").clicked() {
                        let _ = self.store.set_draft_status(&id, DraftStatus::Discarded);
                        self.status = "Draft discarded.".into();
                    }
                } else {
                    ui.label(format!("This draft is {:?} — read only.", d.status));
                }
            });
            ui.separator();
            ui.label(egui::RichText::new("Version history").strong());
            if let Ok(versions) = self.store.draft_versions(&id) {
                egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                    for v in versions.iter().rev() {
                        ui.label(format!(
                            "v{} · {} · {} — {}",
                            v.version,
                            v.edited_by,
                            v.created_at.format("%b %e %H:%M"),
                            v.subject
                        ));
                        ui.label(egui::RichText::new(&v.body_text).color(theme::hex(&theme.muted_text)).small());
                    }
                });
            }
        });
    }

    // ---- Settings (VIP list) ---------------------------------------------------
    fn settings_view(&mut self, ctx: &egui::Context) {
        let theme = self.current_theme().clone();
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("Settings");
            ui.separator();
            ui.label(egui::RichText::new("★ VIP list").heading());
            ui.label(
                egui::RichText::new("VIP mail always lands in the Focused inbox, regardless of focus rules. Marking a VIP is your call — agents can maintain this list over MCP only when you ask them to.")
                    .color(theme::hex(&theme.muted_text)),
            );
            ui.horizontal(|ui| {
                ui.label("Email:");
                ui.add(egui::TextEdit::singleline(&mut self.vip_email).desired_width(220.0));
                ui.label("Name:");
                ui.add(egui::TextEdit::singleline(&mut self.vip_name).desired_width(160.0));
                if ui.button("Add VIP").clicked() && !self.vip_email.trim().is_empty() {
                    let name = if self.vip_name.trim().is_empty() { None } else { Some(self.vip_name.trim().to_string()) };
                    let _ = self.store.add_vip(self.vip_email.trim(), name, "user");
                    self.vip_email.clear();
                    self.vip_name.clear();
                    self.refresh_vips();
                    self.refresh_messages();
                    self.save_settings_doc();
                }
            });
            ui.separator();
            let vips = self.store.list_vips().unwrap_or_default();
            if vips.is_empty() {
                ui.label("No VIPs yet. Tip: open any message and click “☆ Make VIP”.");
            }
            let mut remove: Option<String> = None;
            for v in &vips {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("★").color(theme::hex(&theme.accent)));
                    ui.label(match &v.name {
                        Some(n) => format!("{n} <{}>", v.email),
                        None => v.email.clone(),
                    });
                    ui.label(egui::RichText::new(format!("added by {}", v.added_by)).color(theme::hex(&theme.muted_text)).small());
                    if ui.small_button("Remove").clicked() {
                        remove = Some(v.email.clone());
                    }
                });
            }
            if let Some(email) = remove {
                let _ = self.store.remove_vip(&email);
                self.refresh_vips();
                self.refresh_messages();
                self.save_settings_doc();
            }
            ui.separator();
            ui.label(egui::RichText::new("Themes").heading());
            ui.label("Themes are data files (themes/*.toml) and switch live from the picker in the top bar — Light, Dark, High Contrast and Warm ship at launch. Accounts are configured per the README (no credentials are stored in this UI yet).");

            // ---- MCP permissions ------------------------------------------
            ui.separator();
            ui.label(egui::RichText::new("🔐 MCP Permissions").heading());
            ui.label(
                egui::RichText::new("Control what AI agents may do through the MCP server. Permissions are enforced by the server on every call and can ONLY be changed here (or in the Settings document) — never through MCP itself, so an agent cannot grant itself access. Safe defaults: read + write tools on; destructive/send-class tools OFF until you enable them.")
                    .color(theme::hex(&theme.muted_text)),
            );
            let mut enabled = self.perm_map.get("server_enabled").map(|v| v != "false").unwrap_or(true);
            if ui.checkbox(&mut enabled, "MCP server enabled (kill switch — off refuses every tool call)").changed() {
                self.perm_map.insert("server_enabled".into(), enabled.to_string());
                self.save_perm_map();
            }
            egui::ScrollArea::vertical().id_salt("perm-tools").max_height(240.0).show(ui, |ui| {
                let mut changed = false;
                for tool_name in ALL_TOOLS {
                    let class = northbound_core::permissions::classify(tool_name);
                    let key = format!("tool.{tool_name}");
                    let mut allowed = self
                        .perm_map
                        .get(&key)
                        .map(|v| v == "allow" || v == "true")
                        .unwrap_or(!matches!(class, northbound_core::permissions::ToolClass::Destructive));
                    ui.horizontal(|ui| {
                        if ui.checkbox(&mut allowed, *tool_name).changed() {
                            self.perm_map.insert(key.clone(), if allowed { "allow".into() } else { "deny".into() });
                            changed = true;
                        }
                        ui.label(
                            egui::RichText::new(northbound_core::permissions::class_name(class))
                                .color(theme::hex(&theme.muted_text))
                                .small(),
                        );
                    });
                }
                if changed {
                    self.save_perm_map();
                }
            });
            ui.horizontal(|ui| {
                ui.label("Per-client override — client:");
                ui.add(egui::TextEdit::singleline(&mut self.perm_client).desired_width(150.0));
                ui.label("tool:");
                ui.add(egui::TextEdit::singleline(&mut self.perm_tool).desired_width(150.0));
                if ui.button("Allow").clicked() && !self.perm_client.is_empty() && !self.perm_tool.is_empty() {
                    self.perm_map.insert(format!("client.{}.{}", self.perm_client, self.perm_tool), "allow".into());
                    self.save_perm_map();
                }
                if ui.button("Deny").clicked() && !self.perm_client.is_empty() && !self.perm_tool.is_empty() {
                    self.perm_map.insert(format!("client.{}.{}", self.perm_client, self.perm_tool), "deny".into());
                    self.save_perm_map();
                }
            });
            let client_lines: Vec<String> = self
                .perm_map
                .keys()
                .filter(|k| k.starts_with("client."))
                .cloned()
                .collect();
            for k in client_lines {
                ui.horizontal(|ui| {
                    ui.label(format!("{k}: {}", self.perm_map.get(&k).cloned().unwrap_or_default()));
                    if ui.small_button("Remove").clicked() {
                        self.perm_map.remove(&k);
                        self.save_perm_map();
                    }
                });
            }

            // ---- Signatures -------------------------------------------------
            ui.separator();
            ui.label(egui::RichText::new("✒ Signatures").heading());
            ui.label(
                egui::RichText::new("HTML signatures, per account. The account's DEFAULT signature is automatically appended to every new email and agent draft — no prompt, no toggle. You can switch or remove it while composing. Stored in the Drive Settings document.")
                    .color(theme::hex(&theme.muted_text)),
            );
            ui.horizontal(|ui| {
                ui.label("Account:");
                egui::ComboBox::from_id_salt("sig-account")
                    .selected_text(self.sig_account.clone())
                    .show_ui(ui, |ui| {
                        for a in &self.accounts {
                            ui.selectable_value(&mut self.sig_account, a.id.clone(), &a.display_name);
                        }
                    });
            });
            let sigs = self.store.list_signatures(Some(&self.sig_account)).unwrap_or_default();
            let mut delete_sig: Option<String> = None;
            let mut promote_sig: Option<String> = None;
            for sig in &sigs {
                ui.horizontal(|ui| {
                    ui.label(format!(
                        "{}{} — {}",
                        if sig.is_default { "★ default · " } else { "" },
                        sig.name,
                        northbound_core::html::html_to_text(&sig.html).replace('\n', " ")
                    ));
                    if !sig.is_default && ui.small_button("Make default").clicked() {
                        promote_sig = Some(sig.name.clone());
                    }
                    if ui.small_button("Delete").clicked() {
                        delete_sig = Some(sig.name.clone());
                    }
                });
            }
            if let Some(n) = promote_sig {
                if let Some(mut sig) = sigs.iter().find(|x| x.name == n).cloned() {
                    sig.is_default = true;
                    let _ = self.store.set_signature(sig, true);
                    self.save_settings_doc();
                }
            }
            if let Some(n) = delete_sig {
                let _ = self.store.delete_signature(&self.sig_account, &n);
                self.save_settings_doc();
            }
            ui.horizontal(|ui| {
                ui.label("Name:");
                ui.add(egui::TextEdit::singleline(&mut self.sig_name_field).desired_width(160.0));
                ui.checkbox(&mut self.sig_make_default, "Make default");
            });
            ui.label("Signature HTML:");
            ui.add(egui::TextEdit::multiline(&mut self.sig_html_field).desired_rows(3).desired_width(f32::INFINITY).code_editor());
            if ui.button("Save signature").clicked() && !self.sig_name_field.trim().is_empty() {
                let sig = northbound_core::signatures::Signature {
                    account_id: self.sig_account.clone(),
                    name: self.sig_name_field.trim().to_string(),
                    html: self.sig_html_field.clone(),
                    is_default: false,
                };
                let make = self.sig_make_default;
                match self.store.set_signature(sig, make) {
                    Ok(_) => {
                        self.status = "Signature saved (and written to the Settings document).".into();
                        self.save_settings_doc();
                    }
                    Err(e) => self.status = format!("Signature save failed: {e}"),
                }
            }

            // ---- Contacts & Drive -------------------------------------------
            ui.separator();
            ui.label(egui::RichText::new("👥 Contacts storage (Drive)").heading());
            ui.label(
                egui::RichText::new("Contacts and their context live in YOUR drive as open files (vCard + Markdown) — the local store is only a cache. Pick the drive; export writes Northbound/Contacts/*.vcf + *.md into that folder.")
                    .color(theme::hex(&theme.muted_text)),
            );
            let mut drive = self.store.get_setting("contacts_drive").ok().flatten().unwrap_or_else(|| "google".into());
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("contacts-drive")
                    .selected_text(match drive.as_str() {
                        "google" => "Google Drive",
                        "onedrive" => "OneDrive",
                        _ => "Custom folder",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut drive, "google".to_string(), "Google Drive");
                        ui.selectable_value(&mut drive, "onedrive".to_string(), "OneDrive");
                        ui.selectable_value(&mut drive, "custom".to_string(), "Custom folder");
                    });
                ui.label("Folder:");
                let mut path = self.store.get_setting("contacts_drive_path").ok().flatten().unwrap_or_default();
                if ui.add(egui::TextEdit::singleline(&mut path).desired_width(260.0).hint_text("~/Google Drive or any synced folder")).changed() {
                    let _ = self.store.set_setting("contacts_drive_path", &path);
                }
                if ui.button("Save drive choice").clicked() {
                    let _ = self.store.set_setting("contacts_drive", &drive);
                    self.save_settings_doc();
                }
                if ui.button("Export contacts to Drive").clicked() {
                    let root = if path.is_empty() {
                        std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join("Northbound-Drive")
                    } else {
                        std::path::PathBuf::from(path.replace('~', &std::env::var("HOME").unwrap_or_default()))
                    };
                    let pairs: Vec<(northbound_core::Contact, bool)> = self
                        .store
                        .list_contacts()
                        .unwrap_or_default()
                        .into_iter()
                        .map(|c| {
                            let v = self.store.contact_is_vip(&c).unwrap_or(false);
                            (c, v)
                        })
                        .collect();
                    match northbound_core::contacts_drive::export_contacts(&root, &pairs) {
                        Ok(dir) => self.status = format!("Exported {} contacts to {}", pairs.len(), dir.display()),
                        Err(e) => self.status = format!("Export failed: {e}"),
                    }
                }
            });

            // ---- Settings document -------------------------------------------
            ui.separator();
            ui.label(egui::RichText::new("📄 Settings document").heading());
            ui.label(format!("Location: {}", self.doc_path.display()));
            ui.label(
                egui::RichText::new("ALL settings live in this Markdown file in your drive: theme, focus rules, VIP list, MCP permissions, signatures, accounts (no secrets — credentials live only in the OS keychain), folders and defaults. The app reads it on start, watches it for hand-edits, and writes back when you change settings here.")
                    .color(theme::hex(&theme.muted_text)),
            );
            if !self.doc_warning.is_empty() {
                ui.label(egui::RichText::new(&self.doc_warning).color(theme::hex(&theme.accent)));
            }
            ui.horizontal(|ui| {
                if ui.button("Write settings document now").clicked() {
                    self.save_settings_doc();
                    self.status = format!("Settings written to {}", self.doc_path.display());
                }
                if ui.button("Reload from document").clicked() {
                    self.adopt_settings_doc();
                    self.refresh_vips();
                    self.refresh_messages();
                    self.load_rules_into_editor();
                    self.status = "Settings reloaded from the document.".into();
                }
            });
        });
    }
}

fn parse_slot(date: &str, start: &str, end: &str) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
    let d = NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    let s = NaiveTime::parse_from_str(start, "%H:%M").ok()?;
    let e = NaiveTime::parse_from_str(end, "%H:%M").ok()?;
    Some((
        Utc.from_utc_datetime(&d.and_time(s)),
        Utc.from_utc_datetime(&d.and_time(e)),
    ))
}

/// Where the Drive-backed Settings document lives. In production this is a
/// folder synced by Google Drive / OneDrive; $NORTHBOUND_SETTINGS overrides,
/// else ~/Northbound/Settings.md (point it into your synced drive folder).
fn settings_doc_path() -> std::path::PathBuf {
    if let Ok(p) = std::env::var("NORTHBOUND_SETTINGS") {
        return std::path::PathBuf::from(p);
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    std::path::PathBuf::from(home).join("Northbound").join("Settings.md")
}

impl NorthboundApp {
    // ---- Settings document (Drive-backed) ----------------------------------
    /// Adopt the Drive Settings document into the local store. The document
    /// is the settings source of truth; secrets are never in it (the parser
    /// drops secret-looking keys and reports them in doc_warning).
    fn adopt_settings_doc(&mut self) {
        let Ok(text) = std::fs::read_to_string(&self.doc_path) else {
            return;
        };
        self.doc_mtime = std::fs::metadata(&self.doc_path).and_then(|m| m.modified()).ok();
        let doc = northbound_core::settings_doc::SettingsDoc::from_markdown(&text);
        if !doc.dropped_secret_keys.is_empty() {
            self.doc_warning = format!(
                "Settings document: dropped secret-like keys (never stored): {}",
                doc.dropped_secret_keys.join(", ")
            );
        }
        if let Some(t) = &doc.theme {
            let _ = self.store.set_setting("theme", t);
            if let Some(idx) = self.themes.iter().position(|x| &x.name == t) {
                self.theme_idx = idx;
            }
        }
        let _ = self.store.save_focus_rules(&doc.focus_rules);
        for v in &doc.vips {
            let _ = self.store.add_vip(&v.email, v.name.clone(), "settings-doc");
        }
        if !doc.mcp.is_empty() {
            if let Ok(j) = serde_json::to_string(&doc.mcp) {
                let _ = self.store.set_setting("mcp_permissions", &j);
            }
            self.load_perm_map();
        }
        for (key, html) in &doc.signatures {
            if let Some((account, name)) = key.split_once('/') {
                let make_default = doc
                    .defaults
                    .get(&format!("signature_default.{account}"))
                    .map(|d| d == name)
                    .unwrap_or(false);
                let _ = self.store.set_signature(
                    northbound_core::signatures::Signature {
                        account_id: account.to_string(),
                        name: name.to_string(),
                        html: html.clone(),
                        is_default: false,
                    },
                    make_default,
                );
            }
        }
        for (k, v) in &doc.defaults {
            if k == "nav_collapsed" {
                self.nav_collapsed = v == "true";
            }
            let _ = self.store.set_setting(k, v);
        }
    }

    /// Write current settings back to the Drive Settings document.
    fn save_settings_doc(&mut self) {
        let mut doc = northbound_core::settings_doc::SettingsDoc::default();
        doc.theme = Some(self.current_theme().name.clone());
        doc.focus_rules = self.store.get_focus_rules().unwrap_or_default();
        doc.vips = self.store.list_vips().unwrap_or_default();
        doc.mcp = self.perm_map.clone();
        if let Ok(book) = self.store.signature_book() {
            for (account, sigs) in &book {
                for sig in sigs {
                    doc.signatures.insert(format!("{account}/{}", sig.name), sig.html.clone());
                    if sig.is_default {
                        doc.defaults.insert(format!("signature_default.{account}"), sig.name.clone());
                    }
                }
            }
        }
        doc.accounts = self
            .accounts
            .iter()
            .map(|a| (a.display_name.clone(), format!("{:?}", a.kind), a.email.clone()))
            .collect();
        doc.defaults.insert("nav_collapsed".into(), self.nav_collapsed.to_string());
        if let Ok(Some(d)) = self.store.get_setting("contacts_drive") {
            doc.defaults.insert("contacts_drive".into(), d);
        }
        if let Some(parent) = self.doc_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if std::fs::write(&self.doc_path, doc.to_markdown()).is_ok() {
            self.doc_mtime = std::fs::metadata(&self.doc_path).and_then(|m| m.modified()).ok();
        }
    }

    // ---- Folder dialog -------------------------------------------------------
    fn folder_dialog_window(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.folder_dialog.take() else { return };
        let mut open = true;
        let mut confirm = false;
        let mut cancel = false;
        let title = match &dlg {
            FolderDialog::Create { .. } => "New folder",
            FolderDialog::Rename { .. } => "Rename folder",
            FolderDialog::Delete { .. } => "Delete folder",
        };
        egui::Window::new(title).open(&mut open).resizable(false).show(ctx, |ui| {
            match &mut dlg {
                FolderDialog::Create { parent, name } => {
                    if !parent.is_empty() {
                        ui.label(format!("Inside: {parent}"));
                    }
                    ui.label("Folder name:");
                    ui.text_edit_singleline(name);
                }
                FolderDialog::Rename { old, name } => {
                    ui.label(format!("Rename {old} to:"));
                    ui.text_edit_singleline(name);
                }
                FolderDialog::Delete { name } => {
                    ui.label(format!(
                        "Delete folder {name}? Its messages move to Trash — mail is never deleted by deleting a folder."
                    ));
                }
            }
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() {
                    confirm = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });
        if confirm {
            let account = self.selected_account.clone();
            match &dlg {
                FolderDialog::Create { parent, name } => {
                    let path = if parent.is_empty() {
                        name.trim().to_string()
                    } else {
                        format!("{parent}/{}", name.trim())
                    };
                    match self.store.create_folder(&account, &path) {
                        Ok(_) => self.status = format!("Folder created: {path} (mirrors to the provider on sync)."),
                        Err(e) => self.status = format!("Create folder failed: {e}"),
                    }
                }
                FolderDialog::Rename { old, name } => {
                    match self.store.rename_folder(&account, old, name.trim()) {
                        Ok(_) => {
                            if self.selected_folder == *old {
                                self.selected_folder = name.trim().to_string();
                            }
                            self.status = format!("Folder renamed to {}.", name.trim());
                        }
                        Err(e) => self.status = format!("Rename failed: {e}"),
                    }
                }
                FolderDialog::Delete { name } => {
                    match self.store.delete_folder(&account, name) {
                        Ok(_) => self.status = format!("Folder {name} deleted; its messages are in Trash."),
                        Err(e) => self.status = format!("Delete failed: {e}"),
                    }
                }
            }
            self.refresh_folders();
            self.refresh_messages();
        }
        if !cancel && open {
            self.folder_dialog = Some(dlg);
        }
    }
}

impl NorthboundApp {
    // ---- People (contacts) ---------------------------------------------------
    fn load_contact_into_editor(&mut self, c: &northbound_core::Contact) {
        self.selected_contact = Some(c.id.clone());
        self.c_name = c.name.clone();
        self.c_emails = c.emails.join(", ");
        self.c_phones = c.phones.join(", ");
        self.c_org = c.org.clone().unwrap_or_default();
        self.c_groups = c.groups.join(", ");
        self.c_notes = c.notes.clone();
    }

    fn people_view(&mut self, ctx: &egui::Context) {
        let theme = self.current_theme().clone();
        let contacts = if self.people_search.trim().is_empty() {
            self.store.list_contacts().unwrap_or_default()
        } else {
            self.store.search_contacts(self.people_search.trim()).unwrap_or_default()
        };
        let groups = self.store.list_contact_groups().unwrap_or_default();

        egui::SidePanel::left("people-list")
            .resizable(true)
            .default_width(320.0)
            .width_range(240.0..=480.0)
            .show(ctx, |ui| {
                ui.heading("People");
                ui.horizontal(|ui| {
                    ui.label("🔎");
                    ui.add(egui::TextEdit::singleline(&mut self.people_search).hint_text("Search contacts"));
                });
                if !groups.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        if ui.selectable_label(self.group_filter.is_empty(), "All").clicked() {
                            self.group_filter.clear();
                        }
                        for g in &groups {
                            if ui.selectable_label(self.group_filter == *g, g).clicked() {
                                self.group_filter = g.clone();
                            }
                        }
                    });
                }
                ui.separator();
                if ui.button("＋ New contact").clicked() {
                    let c = northbound_core::Contact {
                        id: format!("contact-{}", Utc::now().timestamp_millis()),
                        name: "New contact".into(),
                        emails: vec![],
                        phones: vec![],
                        org: None,
                        notes: String::new(),
                        groups: vec![],
                        source: "local".into(),
                        remote_id: None,
                        custom: Default::default(),
                        updated_at: Utc::now(),
                    };
                    let _ = self.store.upsert_contact(&c);
                    self.load_contact_into_editor(&c);
                }
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for c in &contacts {
                        if !self.group_filter.is_empty() && !c.groups.contains(&self.group_filter) {
                            continue;
                        }
                        let vip = self.store.contact_is_vip(c).unwrap_or(false);
                        let selected = self.selected_contact.as_deref() == Some(c.id.as_str());
                        let label = format!(
                            "{}{}\n{}",
                            if vip { "★ " } else { "" },
                            c.name,
                            c.emails.first().cloned().unwrap_or_default()
                        );
                        if ui.selectable_label(selected, label).clicked() {
                            self.load_contact_into_editor(c);
                        }
                    }
                    if contacts.is_empty() {
                        ui.label("No contacts yet — add one, or sync Graph/Google People.");
                    }
                });
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            let Some(id) = self.selected_contact.clone() else {
                ui.centered_and_justified(|ui| ui.label("Select a contact"));
                return;
            };
            let Some(contact) = self.store.get_contact(&id).ok().flatten() else {
                ui.label("Contact no longer exists.");
                return;
            };
            let is_vip = self.store.contact_is_vip(&contact).unwrap_or(false);
            ui.horizontal(|ui| {
                ui.heading(if is_vip { format!("★ {}", contact.name) } else { contact.name.clone() });
                ui.label(
                    egui::RichText::new(format!("source: {}", contact.source))
                        .color(theme::hex(&theme.muted_text))
                        .small(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if is_vip {
                        if ui.button("★ VIP (remove)").clicked() {
                            let _ = self.store.set_contact_vip(&contact, false, "user");
                            self.refresh_vips();
                            self.refresh_messages();
                            self.save_settings_doc();
                        }
                    } else if ui.button("☆ Make VIP").clicked() {
                        let _ = self.store.set_contact_vip(&contact, true, "user");
                        self.refresh_vips();
                        self.refresh_messages();
                        self.save_settings_doc();
                        self.status = format!("{} is now a VIP — their mail always lands in Focused.", contact.name);
                    }
                });
            });
            ui.separator();
            egui::Grid::new("contact-edit").num_columns(2).show(ui, |ui| {
                ui.label("Name:");
                ui.add(egui::TextEdit::singleline(&mut self.c_name).desired_width(320.0));
                ui.end_row();
                ui.label("Emails (comma-sep):");
                ui.add(egui::TextEdit::singleline(&mut self.c_emails).desired_width(320.0));
                ui.end_row();
                ui.label("Phones:");
                ui.add(egui::TextEdit::singleline(&mut self.c_phones).desired_width(320.0));
                ui.end_row();
                ui.label("Org:");
                ui.add(egui::TextEdit::singleline(&mut self.c_org).desired_width(320.0));
                ui.end_row();
                ui.label("Groups:");
                ui.add(egui::TextEdit::singleline(&mut self.c_groups).desired_width(320.0));
                ui.end_row();
            });
            ui.label("Notes (stored with the contact; exported to the drive Markdown file):");
            ui.add(egui::TextEdit::multiline(&mut self.c_notes).desired_rows(4).desired_width(f32::INFINITY));
            ui.horizontal(|ui| {
                if ui.button("💾 Save contact").clicked() {
                    let split = |v: &str| -> Vec<String> {
                        v.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()
                    };
                    let updated = northbound_core::Contact {
                        name: self.c_name.clone(),
                        emails: split(&self.c_emails),
                        phones: split(&self.c_phones),
                        org: if self.c_org.trim().is_empty() { None } else { Some(self.c_org.trim().to_string()) },
                        groups: split(&self.c_groups),
                        notes: self.c_notes.clone(),
                        updated_at: Utc::now(),
                        ..contact.clone()
                    };
                    let _ = self.store.upsert_contact(&updated);
                    self.status = "Contact saved (local cache; export to Drive from Settings to update the source of truth).".into();
                }
                if ui.button("🗑 Delete").clicked() {
                    let _ = self.store.delete_contact(&id);
                    self.selected_contact = None;
                }
                match &self.merge_source {
                    None => {
                        if ui.button("Merge another contact into this one…").clicked() {
                            self.merge_source = Some(id.clone());
                        }
                    }
                    Some(src) if *src == id => {
                        ui.label("Merge armed: open the OTHER contact (the one to keep) and press 'Merge the marked contact into this one'.");
                        if ui.button("Cancel merge").clicked() {
                            self.merge_source = None;
                        }
                    }
                    Some(src) => {
                        let src = src.clone();
                        if ui.button("Merge the marked contact into this one").clicked() {
                            match self.store.merge_contacts(&id, &src) {
                                Ok(_) => {
                                    self.status = "Contacts merged.".into();
                                    self.merge_source = None;
                                }
                                Err(e) => self.status = format!("Merge failed: {e}"),
                            }
                        }
                        if ui.button("Cancel merge").clicked() {
                            self.merge_source = None;
                        }
                    }
                }
            });
            ui.separator();
            // Their mail + meetings.
            let emails = contact.emails.clone();
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.label(egui::RichText::new("Recent mail").strong());
                let mut shown = 0;
                for e in &emails {
                    for m in self.store.search_messages(e, 8).unwrap_or_default() {
                        ui.label(format!("• {} — {}", m.sender, m.subject));
                        shown += 1;
                    }
                }
                if shown == 0 {
                    ui.label(egui::RichText::new("No mail found for this contact.").color(theme::hex(&theme.muted_text)));
                }
                ui.separator();
                ui.label(egui::RichText::new("Meetings").strong());
                let now = Utc::now();
                let mut mshown = 0;
                for ev in self.store.list_events(now - Duration::days(60), now + Duration::days(60)).unwrap_or_default() {
                    if ev.attendees.iter().any(|a| emails.iter().any(|e| e.eq_ignore_ascii_case(&a.email))) {
                        ui.label(format!("• {} — {}", ev.start.format("%b %e %H:%M"), ev.title));
                        mshown += 1;
                    }
                }
                if mshown == 0 {
                    ui.label(egui::RichText::new("No meetings with this contact.").color(theme::hex(&theme.muted_text)));
                }
            });
        });
    }
}

/// Wrap the current selection in the compose editor with `before`/`after`
/// HTML, or insert `before + placeholder + after` at the cursor.
fn fmt_wrap(ctx: &egui::Context, body: &mut String, before: &str, after: &str, placeholder: &str) {
    let (start, end) = compose_cursor(ctx, body);
    let selected: String = body.chars().skip(start).take(end - start).collect();
    let inner = if selected.is_empty() { placeholder.to_string() } else { selected };
    replace_char_range(body, start, end, &format!("{before}{inner}{after}"));
}

/// Insert raw HTML at the cursor in the compose editor.
fn fmt_insert(ctx: &egui::Context, body: &mut String, insert: &str) {
    let (start, end) = compose_cursor(ctx, body);
    replace_char_range(body, start, end, insert);
}

fn compose_cursor(ctx: &egui::Context, body: &str) -> (usize, usize) {
    if let Some(state) = egui::TextEdit::load_state(ctx, egui::Id::new("compose-body")) {
        if let Some(range) = state.cursor.char_range() {
            let a = range.primary.index.min(body.chars().count());
            let b = range.secondary.index.min(body.chars().count());
            return if a <= b { (a, b) } else { (b, a) };
        }
    }
    let n = body.chars().count();
    (n, n)
}

fn replace_char_range(body: &mut String, start: usize, end: usize, replacement: &str) {
    let head: String = body.chars().take(start).collect();
    let tail: String = body.chars().skip(end).collect();
    *body = format!("{head}{replacement}{tail}");
}
