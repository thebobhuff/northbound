//! Render sanitized HTML blocks (from northbound-core::html) as native egui
//! widgets: styled text runs, clickable links, headings, lists, quotes.
//! No webview and no remote resources are ever loaded.

use crate::theme::{hex, Theme};
use northbound_core::html::{Block, Span};

fn span_text(span: &Span, theme: &Theme) -> egui::RichText {
    let mut t = egui::RichText::new(&span.text);
    if span.bold {
        t = t.strong();
    }
    if span.italic {
        t = t.italics();
    }
    if span.code {
        t = t.monospace().background_color(hex(&theme.selection));
    }
    if span.link.is_some() {
        t = t.color(hex(&theme.accent)).underline();
    }
    t
}

fn render_spans(ui: &mut egui::Ui, spans: &[Span], theme: &Theme) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for span in spans {
            if let Some(url) = &span.link {
                if ui.link(span_text(span, theme)).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url.clone()));
                }
            } else {
                // Split on newlines (<br>) into separate rows.
                let mut first = true;
                for part in span.text.split('\n') {
                    if !first {
                        ui.end_row();
                    }
                    first = false;
                    if !part.is_empty() {
                        let mut s = span.clone();
                        s.text = part.to_string();
                        ui.label(span_text(&s, theme));
                    }
                }
            }
        }
    });
}

pub fn render_blocks(ui: &mut egui::Ui, blocks: &[Block], theme: &Theme) {
    for block in blocks {
        match block {
            Block::Paragraph(spans) => {
                render_spans(ui, spans, theme);
                ui.add_space(6.0);
            }
            Block::Heading(level, spans) => {
                let size = match level {
                    1 => 24.0,
                    2 => 20.0,
                    3 => 17.0,
                    _ => 15.0,
                };
                ui.horizontal_wrapped(|ui| {
                    for span in spans {
                        let mut t = span_text(span, theme).size(size);
                        if span.link.is_some() {
                            t = t.color(hex(&theme.accent)).underline();
                        }
                        ui.label(t);
                    }
                });
                ui.add_space(4.0);
            }
            Block::ListItem(spans) => {
                ui.horizontal_top(|ui| {
                    ui.label("•  ");
                    ui.vertical(|ui| render_spans(ui, spans, theme));
                });
            }
            Block::Quote(spans) => {
                egui::Frame::none()
                    .fill(hex(&theme.selection).gamma_multiply(0.45))
                    .inner_margin(egui::Margin::same(8.0))
                    .show(ui, |ui| render_spans(ui, spans, theme));
                ui.add_space(6.0);
            }
            Block::Code(text) => {
                egui::Frame::none()
                    .fill(hex(&theme.selection).gamma_multiply(0.45))
                    .inner_margin(egui::Margin::same(8.0))
                    .show(ui, |ui| {
                        ui.label(egui::RichText::new(text).monospace());
                    });
                ui.add_space(6.0);
            }
            Block::Rule => {
                ui.separator();
            }
        }
    }
}
