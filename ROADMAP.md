# Northbound Roadmap

## Future: Drive & Vault (not v1)

In a future update, Northbound grows from mail + calendar + people into the
user's whole working memory — without a Northbound cloud:

- **Drive folder navigation inside Northbound** — browse OneDrive and
  Google Drive folders from the app (same unified, provider-agnostic model
  as mail and calendar), open and attach files, save attachments straight
  to a drive folder.
- **A built-in notes vault (Obsidian-style)** stored in those drives as
  plain Markdown files the user owns:
  - `[[wikilinks]]` between notes, **backlinks** ("what links here"),
  - **daily notes**,
  - notes **linked to emails, people, and meetings** — a meeting note knows
    its event and attendees; a person note is the same Markdown context file
    the Contacts storage model already writes next to each vCard.
- Because contacts/context and settings already live in the user's drive as
  open files (vCard + Markdown, Settings.md), the vault is a natural
  extension of the same architecture: local app, user's files, no lock-in.

## Also on the roadmap (from the README's honest gap list)

Live sync wiring into the app (IMAP IDLE / Graph delta), attachment
download/view, FTS search incl. attachment text, OS keychain for secrets,
recurring-event UI, dynamic extension loading, MCP HTTP OAuth, code
signing/notarization for macOS releases.
