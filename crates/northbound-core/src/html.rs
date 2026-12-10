//! HTML email support.
//!
//! Rendering: sanitize with `ammonia` (scripts, forms, event handlers, remote
//! tracking patterns stripped by the default policy), then convert the clean
//! HTML into a small block/span model the egui UI renders natively — no webview,
//! no remote image loading (privacy + offline), links are clickable spans.
//!
//! Compose: the app edits HTML (with a plain-text fallback derived from it).

use scraper::{Html, Node};

#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub link: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Paragraph(Vec<Span>),
    Heading(u8, Vec<Span>),
    ListItem(Vec<Span>),
    Quote(Vec<Span>),
    Code(String),
    Rule,
}

/// Sanitize untrusted message HTML.
pub fn sanitize(html: &str) -> String {
    ammonia::clean(html)
}

#[derive(Default, Clone, Copy)]
struct Style {
    bold: bool,
    italic: bool,
    code: bool,
}

fn push_span(spans: &mut Vec<Span>, text: &str, style: Style, link: &Option<String>) {
    let text = text.replace('\u{a0}', " ");
    if text.is_empty() {
        return;
    }
    if let Some(last) = spans.last_mut() {
        if last.bold == style.bold && last.italic == style.italic && last.code == style.code && &last.link == link {
            last.text.push_str(&text);
            return;
        }
    }
    spans.push(Span { text, bold: style.bold, italic: style.italic, code: style.code, link: link.clone() });
}

fn walk(node: ego_tree::NodeRef<Node>, style: Style, link: &Option<String>, spans: &mut Vec<Span>, blocks: &mut Vec<Block>) {
    match node.value() {
        Node::Text(t) => push_span(spans, &t.text, style, link),
        Node::Element(el) => {
            let name = el.name();
            let mut style = style;
            let mut link = link.clone();
            match name {
                "b" | "strong" => style.bold = true,
                "i" | "em" => style.italic = true,
                "code" => style.code = true,
                "a" => {
                    if let Some(href) = el.attr("href") {
                        link = Some(href.to_string());
                    }
                }
                "br" => push_span(spans, "\n", style, &link),
                "p" | "div" | "tr" => {
                    for child in node.children() {
                        walk(child, style, &link, spans, blocks);
                    }
                    if !spans.is_empty() {
                        blocks.push(Block::Paragraph(std::mem::take(spans)));
                    }
                    return;
                }
                "h1" | "h2" | "h3" | "h4" => {
                    let level: u8 = name[1..].parse().unwrap_or(2);
                    let mut inner = Vec::new();
                    for child in node.children() {
                        walk(child, Style { bold: true, ..style }, &link, &mut inner, blocks);
                    }
                    if !inner.is_empty() {
                        blocks.push(Block::Heading(level, inner));
                    }
                    return;
                }
                "li" => {
                    let mut inner = Vec::new();
                    for child in node.children() {
                        walk(child, style, &link, &mut inner, blocks);
                    }
                    if !inner.is_empty() {
                        blocks.push(Block::ListItem(inner));
                    }
                    return;
                }
                "blockquote" => {
                    let mut inner = Vec::new();
                    for child in node.children() {
                        walk(child, style, &link, &mut inner, blocks);
                    }
                    if !inner.is_empty() {
                        blocks.push(Block::Quote(inner));
                    }
                    return;
                }
                "pre" => {
                    let text = collect_text(node);
                    if !text.trim().is_empty() {
                        blocks.push(Block::Code(text));
                    }
                    return;
                }
                "hr" => {
                    blocks.push(Block::Rule);
                    return;
                }
                "img" => {
                    // Remote images are never loaded; show the alt text as a placeholder.
                    let alt = el.attr("alt").unwrap_or("");
                    push_span(spans, &format!("[image: {alt}]"), style, &link);
                    return;
                }
                _ => {}
            }
            for child in node.children() {
                walk(child, style, &link, spans, blocks);
            }
        }
        _ => {
            for child in node.children() {
                walk(child, style, link, spans, blocks);
            }
        }
    }
}

fn collect_text(node: ego_tree::NodeRef<Node>) -> String {
    let mut out = String::new();
    if let Node::Text(t) = node.value() {
        out.push_str(&t.text);
    }
    for child in node.children() {
        out.push_str(&collect_text(child));
    }
    out
}

/// Convert (sanitized) HTML into render blocks for the reading pane.
pub fn html_to_blocks(html: &str) -> Vec<Block> {
    let clean = sanitize(html);
    let doc = Html::parse_fragment(&clean);
    let mut blocks = Vec::new();
    let mut spans = Vec::new();
    for child in doc.tree.root().children() {
        walk(child, Style::default(), &None, &mut spans, &mut blocks);
    }
    if !spans.is_empty() {
        blocks.push(Block::Paragraph(spans));
    }
    blocks.retain(|b| match b {
        Block::Paragraph(s) | Block::ListItem(s) | Block::Quote(s) => {
            s.iter().any(|sp| !sp.text.trim().is_empty())
        }
        Block::Heading(_, s) => s.iter().any(|sp| !sp.text.trim().is_empty()),
        _ => true,
    });
    blocks
}

/// Derive a plain-text fallback from HTML (for multipart sends and snippets).
pub fn html_to_text(html: &str) -> String {
    html_to_blocks(html)
        .iter()
        .map(|b| match b {
            Block::Paragraph(s) | Block::Heading(_, s) | Block::Quote(s) => {
                s.iter().map(|sp| sp.text.as_str()).collect::<String>()
            }
            Block::ListItem(s) => format!("• {}", s.iter().map(|sp| sp.text.as_str()).collect::<String>()),
            Block::Code(t) => t.clone(),
            Block::Rule => "———".to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Escape user text and wrap paragraphs — used when the user composes in
/// plain mode but the account sends HTML, and for the compose preview.
pub fn text_to_html(text: &str) -> String {
    let esc = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    esc.split("\n\n")
        .map(|p| format!("<p>{}</p>", p.replace('\n', "<br>")))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_scripts() {
        let blocks = html_to_blocks("<p>hi</p><script>alert(1)</script>");
        let text = format!("{blocks:?}");
        assert!(text.contains("hi"));
        assert!(!text.contains("alert"));
    }

    #[test]
    fn bold_and_links() {
        let blocks = html_to_blocks(r#"<p>Hello <b>world</b> <a href="https://example.com">link</a></p>"#);
        match &blocks[0] {
            Block::Paragraph(spans) => {
                assert!(spans.iter().any(|s| s.bold && s.text.contains("world")));
                assert!(spans.iter().any(|s| s.link.as_deref() == Some("https://example.com")));
            }
            other => panic!("unexpected block {other:?}"),
        }
    }
}
