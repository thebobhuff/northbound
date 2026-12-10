<p align="center">
  <img src="assets/northbound-icon.png" alt="Northbound logo" width="160">
</p>

<h1 align="center">Northbound</h1>

<p align="center">
  <a href="https://github.com/thebobhuff/northbound/actions/workflows/ci.yml"><img src="https://github.com/thebobhuff/northbound/actions/workflows/ci.yml/badge.svg" alt="Build status"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="License: MIT"></a>
  <img src="https://img.shields.io/badge/Rust-edition%202021-orange.svg" alt="Rust edition 2021">
  <img src="https://img.shields.io/badge/platform-macOS-lightgrey.svg" alt="Platform: macOS first">
  <img src="https://img.shields.io/badge/MCP-spec%202025--11--25-purple.svg" alt="MCP spec 2025-11-25">
</p>

<p align="center"><strong>An email client whose inbox is run by your AI agent — and whose send button only you can press.</strong></p>

Northbound is a local, macOS-first desktop email client written in Rust — an
Outlook replacement that is provider-agnostic (any IMAP/SMTP mailbox,
Microsoft 365, Gmail/Google), connects **directly to your provider** (no
cloud relay, no ads, ever), and is built from day one to be driven by AI
agents through the Model Context Protocol. Why it exists: the ranked,
researched list of what people hate about Outlook is in
[docs/punch-list.md](docs/punch-list.md).

| Feature | What it does |
|---|---|
| **Focused Inbox via MCP** | Explainable rule engine splits Inbox into Focused / Other; any MCP agent can triage it (`get_focused_inbox`, `bulk_triage`, `set_focus_rules`, `get_daily_digest`…). Every classification carries a human-readable reason. |
| **AI Draft Queue** | Agents write drafts via MCP; you review, edit (full version history), and send — **there is no MCP tool that can send**. |
| **VIP list** | One-click ☆ Make VIP; VIP mail always lands in Focused, gets a ★ badge and its own view; manageable in Settings and over MCP (user's call by default). |
| **Unified calendar** | Google + Microsoft 365 + local calendars in one view; create/edit/delete, RSVP, free/busy conflict warnings, Teams join links on M365 events. |
| **HTML email** | Sanitized HTML rendering (no scripts, no remote images) and HTML compose with live preview; multipart sends. |
| **Signatures** | Multiple HTML signatures per mailbox, one default per account (e.g. professional vs personal); the sending account's signature is applied automatically to every email — no prompt. |
| **Theming & extensions** | 4 data-file themes (Light, Dark, High Contrast, Warm) switching live; an `Extension` trait for sidebar panels + commands. |
| **Folder nav that folds away** | Collapsible left nav (icon rail ⇄ full tree, state remembered), nested folders with unread counts, create/rename/delete via right-click, drag-and-drop messages between folders, smart views (Focused / Other / ★ VIP). Folder ops mirror to the server (IMAP CREATE/RENAME/DELETE, Graph mailFolders). |
| **People (contacts)** | Unified contacts from Graph, Google People and local; detail view with the person's mail, meetings and notes; groups; merge duplicates; **VIP status lives on the contact**. Contacts are stored in *your* Drive as vCard + Markdown — the local store is only a cache. |
| **Signatures** | Multiple named HTML signatures per account, one default each — and the default is **automatically appended to every email and agent draft. The app never asks.** Switch/remove it in the composer if you want. |
| **Settings live in your Drive** | One human-readable Markdown file (`Northbound/Settings.md`) holds ALL settings — theme, focus rules, VIPs, MCP permissions, signatures, accounts, defaults. The app reads it, watches it, writes back. **No credentials ever go in it** — secrets live only in the OS keychain. |
| **MCP permissions** | Per-tool allow/deny, per-client overrides, and a kill switch, edited only by you in the app. Safe defaults: read/write on, **destructive/send-class tools off** until you enable them. |

## Screenshots

All captured from the running app on its built-in demo mailbox.

**Focused Inbox** — note the ★ VIP badge and the explainable focus reason in the reading pane:

![Focused Inbox](docs/screenshots/focused-inbox.png)

**Other inbox** — an HTML newsletter, rendered natively after sanitizing, with the reason it was sorted to Other ("Matches your 'Other' keyword 'newsletter'"):

![Other inbox](docs/screenshots/other-inbox.png)

**AI Draft Queue** — this draft was written by an MCP client (`smoke-test`); only the user's Approve & Send can send it:

![AI Draft Queue](docs/screenshots/draft-queue.png)

**Unified calendar** — Google + M365 in one agenda, Teams event expanded with Join / RSVP:

![Unified calendar](docs/screenshots/calendar.png)

**Folder navigation** — full tree with nested folders, smart views and unread counts; and collapsed to the icon rail (state remembered):

![Folder tree](docs/screenshots/folder-nav.png)

![Collapsed icon rail](docs/screenshots/nav-collapsed.png)

**People** — contact detail with their mail, meetings, notes, groups and VIP toggle:

![People](docs/screenshots/people.png)

**Themes** — data-file themes, switched live (picker, then Dark applied):

![Theme picker](docs/screenshots/theme-picker.png)

![Dark theme](docs/screenshots/themes-dark.png)

---

> **Headline features of v1**
> 1. **Focused Inbox, run by AI over MCP** — an explainable rule engine splits
>    your inbox into *Focused* (what matters) and *Other*, and any MCP client
>    can triage it for you.
> 2. **AI Draft Queue** — agents write drafts; **only you can send them**, from
>    the desktop UI. (See the draft-approval rule below.)
> 3. **A spec-current MCP server** (mail, calendar, focus, drafts, VIPs) that
>    works with *any* MCP host, not just Claude.

This is a **v1 foundation**, not a finished Outlook clone. It compiles and runs
with a built-in demo mailbox; real-account sync, calendar/contacts parity and
more are on the honest roadmap at the bottom.

---

## Architecture

```
                        ┌────────────────────────────────────────────┐
                        │           northbound-app (egui)            │
                        │  3-pane mail · unified calendar · drafts   │
                        │  themes (TOML data files) · extensions     │
                        └───────────────┬────────────────────────────┘
                                        │ reads/writes
                        ┌───────────────▼────────────────────────────┐
   any MCP host ──────► │              northbound-core               │
 (Claude Desktop,       │  model · SQLite store · HTML sanitize/     │
  Muse, other    │  render · Focused Inbox engine · VIP list  │
  agents)               │  Draft Queue · provider traits             │
        │               └───────▲───────────────────────▲────────────┘
        │ stdio /               │                       │
        │ Streamable HTTP       │                       │
   ┌────┴──────────────┐   ┌────┴───────────────────────┴───────────┐
   │  northbound-mcp   │   │          northbound-providers          │
   │  MCP server       │   │  IMAP/SMTP · Microsoft Graph (M365     │
   │  (spec 2025-11-25)│   │  mail + calendar + Teams meetings) ·   │
   └───────────────────┘   │  Google Calendar API                   │
                           └────────────────────────────────────────┘
```

- **northbound-core** — provider-agnostic model (accounts, folders, messages,
  calendars, events, drafts), SQLite local store (rusqlite), HTML sanitizer +
  HTML→render-block converter, the Focused Inbox engine, and provider traits.
  The UI and the MCP server share this store, so an agent sees exactly what
  you see.
- **northbound-providers** — real backends: generic IMAP/SMTP
  (async-imap + lettre, TLS), Microsoft Graph (M365 mail + calendar) with
  OAuth2 device-code sign-in, Google Calendar REST.
- **northbound-mcp** — the MCP server binary (`northbound-mcp`).
- **northbound-app** — the desktop binary (`northbound`), egui/eframe,
  pure Rust, macOS-first, cross-platform second.

## Quickstart — build & run (macOS first)

Prereqs: Rust via [rustup](https://rustup.rs).

```sh
cargo run -p northbound-app            # desktop app (demo mailbox, no credentials needed)
cargo run -p northbound-mcp            # MCP server on stdio
cargo run -p northbound-mcp -- --http 8765   # …plus Streamable HTTP on 127.0.0.1:8765/mcp
./scripts/make_app.sh --release        # build dist/Northbound.app (icon + themes bundled)
cargo test                             # unit tests (HTML sanitizer, focus engine surface)
```

The app icon is `assets/northbound-icon.png` (approved v2: black-and-white
north star + arrow on a navy-to-violet gradient); `make_app.sh` converts it to
`AppIcon.icns` with `sips`/`iconutil` and copies `themes/*.toml` into the
bundle's `Contents/Resources/themes`, where they stay editable.

Data lives in one SQLite file: `~/Library/Application Support/Northbound/
northbound.db` on macOS (override with `$NORTHBOUND_DB`). First run seeds a
clearly-fake demo mailbox + demo Google/M365 calendars.

**Verification note (honest):** the full workspace passes `cargo check` and
`cargo build` and the app + MCP server were run and smoke-tested (the
screenshots above are from the real running UI) — on a Linux x86_64 dev box.
Cross-checking for `aarch64-apple-darwin` from Linux is blocked by the C
cross-toolchain for bundled SQLite, so the macOS build and `Northbound.app`
bundle must be produced on a Mac (`./scripts/make_app.sh --release`); the
code is platform-portable Rust (eframe/winit) with no Linux-only APIs.

## The basics that work

- Three-pane mail: folders · message list · reading pane, with animated
  transitions (sidebar collapse, reading-pane fade/slide, compose/event
  windows fade-and-rise), search, mark read/unread, flag.
- **HTML email is a hard requirement and is built in:** the reading pane
  renders full HTML mail — sanitized with ammonia first (**no remote scripts,
  no event handlers, remote images never loaded, so trackers can't phone
  home** — alt text is shown instead) — then rendered natively (headings,
  bold/italic, links, lists, quotes, code, tables). The composer is a real
  HTML editor: formatting toolbar (bold/italic/underline/links/headings/
  quotes/lists/tables/images), **HTML source view with live preview**,
  signature picker, and a **plain-text fallback part is always generated on
  send** (multipart text + HTML via SMTP/Graph). MCP `send_message` and
  `create_draft` accept `body_html` too. See the Other-inbox screenshot
  above: a sanitized HTML newsletter rendered in the reading pane.
- **Calendar, unified:** Google Calendar + M365 + local events in one agenda
  view with per-calendar toggles, create/edit/delete, invite + RSVP
  (accept/tentative/decline), and free/busy computed across visible calendars
  (conflicts are flagged live in the New Event window).
- **Teams meetings are M365 calendar events.** There is no separate Teams API:
  creating an event on an M365 calendar with "Make this a Teams meeting" sets
  Graph `isOnlineMeeting=true, onlineMeetingProvider=teamsForBusiness`, and
  the join link comes back as the event's `onlineMeeting.joinUrl`, shown in
  the UI as a Join button.

## Configuring accounts

No credentials ship with Northbound and none are stored in the UI yet;
providers take config structs (see `crates/northbound-providers/src/config.rs`)
and secrets are referenced by environment-variable name or token files.

- **IMAP/SMTP (any provider):** host/port/username + `password_env` naming the
  env var that holds your password/app-password. Works with Gmail (IMAP +
  app password), Fastmail, self-hosted, etc.
- **Microsoft 365:** register your own Azure AD app (public client), put its
  client ID + tenant in `GraphConfig`, then run the OAuth2 **device-code**
  flow (`request_device_code` → sign in at the verification URL →
  `poll_for_token`). Tokens cache to a local JSON file. Scopes:
  `Mail.ReadWrite Mail.Send Calendars.ReadWrite offline_access`.
- **Google:** Gmail mail goes through the IMAP provider above; Google
  Calendar uses a token file (`{ "access_token": … }`) from your own OAuth
  flow.

## MCP server

**Spec:** Model Context Protocol **revision 2025-11-25** — the current
protocol version published at modelcontextprotocol.io (checked 2026-12-10).
Implemented by hand in JSON-RPC 2.0 (the official Rust SDK was evaluated; a
hand-rolled implementation pinned to the spec was chosen for exact version
control). Details:

- **Negotiation:** `initialize` accepts 2025-11-25, 2025-06-18, 2025-03-26 and
  2024-11-05 and replies with the client's version when supported, else
  2025-11-25. Stateless per-request `_meta` protocol metadata is also honored,
  so clients that skip `initialize` still work. JSON-RPC batching is rejected
  (removed from the spec in 2025-06-18).
- **Transports:** stdio (newline-delimited JSON) and **Streamable HTTP**
  (`POST /mcp`; `MCP-Protocol-Version` header validated; GET/DELETE → 405).
- **Any client:** Claude Desktop, Muse, MCP Inspector, or any other MCP
  host/agent. Nothing is Claude-specific.
- Tool results include both text content and `structuredContent`.

### Example client config (Claude Desktop / any MCP host)

```json
{
  "mcpServers": {
    "northbound": {
      "command": "/path/to/northbound-mcp",
      "env": { "NORTHBOUND_DB": "/Users/you/Library/Application Support/Northbound/northbound.db" }
    }
  }
}
```

HTTP hosts can instead point at `http://127.0.0.1:8765/mcp` when the server is
started with `--http 8765`.

### Tools (51)

Mail: `list_mailboxes`, `list_folders`, `list_messages`, `search_messages`,
`read_message`, `send_message`, `mark_read` ·
Calendar: `list_calendars`, `list_events`, `create_event`, `respond_to_event`,
`delete_event` ·
Focused Inbox: `get_focused_inbox`, `get_other_inbox`, `triage_message`,
`get_focus_rules`, `set_focus_rules`, `update_focus_rules`,
`learn_from_feedback`, `bulk_triage`, `get_daily_digest` ·
Draft Queue: `create_draft`, `list_drafts`, `get_draft`, `update_draft`,
`approve_draft`, `discard_draft` ·
VIP: `list_vips`, `is_vip`, `add_vip`, `remove_vip` ·
Folders: `create_folder`, `rename_folder`, `delete_folder`, `move_message` ·
Calendar extra: `get_freebusy` (and `list_events` takes `calendar_ids` and tags
each event with its calendar name + source account) ·
People: `list_contacts`, `search_contacts`, `get_contact` (with the person's
mail + meetings), `create_contact`, `update_contact`, `delete_contact`,
`merge_contacts`, `list_contact_groups`, `set_contact_vip` ·
Signatures: `list_signatures`, `get_signature`, `set_signature`,
`delete_signature` ·
App: `get_app_settings`, `set_theme`.

**The parity rule (repo law, see AGENTS.md):** every capability in the app
has an equivalent MCP tool — anything a human can do, an agent can do. The
one deliberate exception is MCP permissions themselves (below).

## MCP permissions — you hold the keys

Enforced by the server on **every** tool call (Settings → MCP Permissions in
the app):

- **Kill switch:** `server_enabled` off refuses everything.
- **Per-tool allow/deny**, grouped by class: **Read** (list/get/search),
  **Write** (triage, drafts, rules, contacts…), **Destructive** (send/delete
  class: `send_message`, `delete_event`, `delete_contact`, `discard_draft`,
  `merge_contacts`, `delete_folder`).
- **Per-client overrides:** `client.<MCP client name>.<tool|class>` beats the
  global setting — trust one agent, restrict another.
- **Safe defaults:** Read + Write allowed; **Destructive denied** until you
  enable it. (Verified: a fresh server refuses `send_message` with a
  permissions error.)
- Permissions are **never** manageable through MCP itself — an agent cannot
  grant itself access. They live in the app and in the Settings document.

## Signatures — automatic, never asked

Multiple named **HTML signatures per account**, one default per account.
**The account's default signature is appended to every new email,
automatically — in the desktop composer and in MCP `create_draft` /
`send_message`.** No prompt, no toggle, no opt-in step. While composing you
can switch to another named signature or remove it for that message; the
default behavior never changes. Manage signatures in Settings → Signatures
or over MCP (`list_signatures`, `get_signature`, `set_signature`,
`delete_signature`). Signatures are stored in the Settings document (below).

## The Settings document — all settings, in your Drive, as Markdown

Every setting lives in ONE human-readable file in the user's cloud drive
(Google Drive or OneDrive synced folder), by default
`~/Northbound/Settings.md` (override with `$NORTHBOUND_SETTINGS`; point it
into your synced drive folder):

- The app **reads it on start**, **watches it** (hand-edits in your drive are
  adopted within seconds), and **writes back** when you change settings in
  the UI.
- Sections: Theme · Focus Rules · VIP · MCP Permissions · Signatures ·
  Accounts · Defaults. Full example:
  [examples/northbound-settings.md](examples/northbound-settings.md).
- **HARD RULE: no credentials, tokens, or OAuth secrets ever go in this
  file.** It holds settings only; secrets live only in the OS keychain. The
  parser enforces this — secret-looking keys are dropped on load and the app
  warns you.

## People — contacts that live in your Drive

The People view aggregates contacts from Microsoft Graph, Google People and
local entries. A contact's detail shows **their mail, their meetings, and
notes**, with groups/lists, add/edit/delete, duplicate merging, and search.
**VIP status lives on the contact** — marking a contact VIP (here, in the
reading pane, or via `set_contact_vip`) puts all their addresses on the VIP
list, so their mail always lands in Focused.

**Storage model:** the source of truth is the user's own drive, not a file
locked inside the app. Each contact exports to
`<drive>/Northbound/Contacts/<name>.vcf` (vCard 3.0) plus a `<name>.md`
Markdown context file (notes, VIP flag, groups, custom fields). The local
SQLite store is a **cache/index for speed**; provider sync (Graph contacts,
Google People) is a second channel where supported. Delete Northbound and
your contacts are still sitting in your drive in open formats.

## Calendar — one unified overlay

All connected accounts at once — M365/Outlook, Google, **and shared
calendars** (e.g. a family calendar shared with you) — in a single agenda.
Each calendar has a color and a **show/hide toggle** in the filter panel;
every event is tagged with the calendar and account it came from. Creating
an event lets you **pick which account/calendar it goes on**; **free/busy is
computed across all visible calendars** and conflicts are flagged while you
create. Over MCP, `list_events` returns the same unified, source-tagged set
(filter with `calendar_ids`) and `get_freebusy` answers availability across
all visible calendars.

## Focused Inbox (headline feature)

Every Inbox message is classified **Focused** or **Other** by a transparent
rule engine — **every classification carries a plain-language reason** (shown
in the reading pane and returned by `read_message` / the inbox tools as
`focus_reason` + `focus_source`). Precedence:

1. Your (or an agent's) explicit triage of that message
2. **VIP senders → always Focused** (see below)
3. Your rules: always-Focused / always-Other senders & domains, keywords
4. Learned history (you moved this sender's mail ≥2 times one way)
5. Heuristics: automated/bulk senders (no-reply, newsletters, unsubscribe
   footers) → Other; flagged mail → Focused
6. Default: Focused ("from a person, no Other rule matched")

An agent's cleanup loop is: `get_daily_digest` → `get_other_inbox` /
`get_focused_inbox` → `triage_message` / `bulk_triage` →
`update_focus_rules` so the fix sticks. The same rules are editable in the UI
(Mail → "Focus rules…"), and the Focused / Other / All / ★ VIP tabs sit above
the message list. v1 is rules + learning counts — no ML model (see roadmap).

## VIP list

- Mark any sender VIP with one click — **☆ Make VIP** in the reading pane
  (★ in the list marks VIP mail) — or manage the list in **Settings**
  (add by address/name, remove, see who added each entry).
- VIP mail **always lands in Focused, regardless of focus rules**, gets a ★
  badge, and has its own ★ VIP view.
- Over MCP: `add_vip`, `remove_vip`, `list_vips`, `is_vip`. **Marking someone
  VIP is the user's call by default** — agents must not silently add VIPs;
  `add_vip` records `added_by: agent:<client>` and the user can audit/remove
  entries in Settings.

## AI Draft Queue — the draft-approval rule

> **Nothing an agent drafts is ever sent without the user's explicit approval
> in the desktop UI.** Agents can `create_draft`, `update_draft`, even
> `approve_draft` (marks it *ready*) — but there is deliberately **no MCP tool
> that sends a draft**, and the `sent` state is only reachable from the
> desktop app's **Approve & Send** button.

The queue view (📝 Draft Queue) shows, per draft: who drafted it (which
agent/client, from its MCP `clientInfo`), which message it replies to, status
(pending / edited / approved / discarded / sent), and the **full version
history** of edits (every save — by agent or by you — snapshots a version).
You review, edit, improve, then send or discard.

## Email signatures

- Multiple HTML signatures per mailbox, with one default per account — a
  professional account sends the professional signature, a personal account
  sends the personal one. Named signatures can also be switched in the
  composer.
- **The signature is applied automatically, every time, with no prompt:**
  every new email started in the app and every draft created through MCP gets
  the sending account's signature. The user can still edit or swap it while
  writing; the default is always on.

## Themes & extensions

**Themes are data files, not code.** Four ship at launch — **Light, Dark,
High Contrast, Warm** (`themes/*.toml`) — switch live from the top-bar picker.
Copy a file, change hex colors, drop it in a `themes/` folder (working dir,
next to the binary, or the bundle's Resources) and it appears in the picker.

**Extensions:** the UI has a plugin surface from day one — an `Extension`
trait (`crates/northbound-app/src/extensions.rs`) that can add a sidebar
**panel** and **commands**. One working example ships: **Mailbox Stats**
(message/unread/flagged counts + a "Count words in selected message" command).
To add your own: implement the trait, register it in `register_extensions()`,
done. (Compiled-in for v1; a dynamic dylib/WASM loader is on the roadmap.)

## Roadmap — what is NOT built yet (honest list)

Full Outlook parity is months of work. The biggest gaps in v1:

- **Live sync wiring:** provider crates are implemented (IMAP fetch/SMTP send,
  Graph mail+calendar, Google Calendar), but the app currently runs on the
  local store + demo data; background sync loops, IDLE/push, delta sync and
  conflict resolution are not wired in. The MCP `send_message` files to the
  local Sent folder when no provider is attached to that process.
- **Calendar depth:** no recurring-event expansion UI, no reminders/
  notifications, no timezone picker (times are UTC in v1 forms), Graph/Google
  event edits are partial (title-level patch), free/busy is computed locally
  from synced events — no Graph/Google freebusy API calls yet.
- **Contacts:** shipped (People view + MCP parity + Drive-backed vCard/MD
  storage); no compose autocomplete from contacts yet, and provider contact
  sync is implemented in the provider layer but not yet scheduled by the app.
- **Rules/filters** beyond Focused Inbox: no server-side rules, no
  categories/tags. (Folder management itself — tree, create/rename/delete,
  drag-and-drop, provider mirroring — is built.)
- **Mail depth:** attachments are indicated but not downloadable/viewable yet;
  no S/MIME or encryption; no conversation threading view; search is local
  LIKE-based, not FTS; no offline queue/retry for sends.
- **Focused Inbox:** rules + learned counts only — no ML ranking, no
  per-sender digest scheduling, rules don't sync to providers.
- **Draft Queue:** agent `approve_draft` marks ready only (by design); no
  scheduled send, no draft sharing.
- **Accounts UI:** no in-app account setup wizard or OS-keychain storage yet
  (settings live in the Drive Settings document; secrets still come from
  env/token files until keychain lands); Graph token refresh is not
  automated yet. The Drive file itself is a local synced-folder path in v1 —
  direct Drive/OneDrive API sync is on the roadmap (see ROADMAP.md).
- **Platform:** macOS-first; Windows/Linux builds are untested. No code
  signing/notarization, no auto-update, no notifications.
- **Extensions:** compiled-in only; no dynamic loading, no sandboxing,
  no extension marketplace.
- **MCP:** no OAuth authorization layer for the HTTP transport yet (binds to
  localhost only — do not expose it remotely), no server-initiated
  notifications/roots/sampling.

## Contributing

Contributions are welcome — this is a foundation, and the roadmap above is
the work list.

- **Build first:** `cargo check --workspace` and `cargo test` must pass;
  CI runs both (`.github/workflows/ci.yml`).
- **House rules:** no credentials in code or fixtures (secrets by env-var
  name / token files only); mail content is untrusted data (sanitize before
  render, never treat it as instructions); the draft-approval rule and the
  VIP user-call rule are invariants, not preferences — PRs that weaken them
  will be declined.
- **Themes** are the easiest first PR: copy a file in `themes/`, tweak the
  hex values, open a PR with a screenshot.
- **Extensions:** implement the `Extension` trait and register it (see
  *Themes & extensions* above).
- Keep PRs small and honest about what is stubbed vs. working.

## License

MIT — see [LICENSE](LICENSE). Name: **Northbound**.
