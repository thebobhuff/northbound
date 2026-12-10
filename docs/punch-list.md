# The Outlook Punch List

Why Northbound exists. This is a condensed, ranked digest of what users
actually hate about Outlook (new Outlook, classic, Mac, and web) from research
conducted 2026-12-10 across Microsoft Q&A, Hacker News friction tracking,
Reddit-mention aggregators, and tech press — full report and method notes in
the research archive; key sources are inline per item. Volume signals:
~1,788 Outlook mentions tracked mid-2024→late-2026 at 55% negative; Hacker
News friction tracking counts 532 people raising Outlook usability problems,
with **search ranked #1**.

The pattern is a stack: a forced, unfinished replacement; core jobs (search,
performance, offline) getting worse; and an inbox that stopped feeling like
the user's. Northbound's v1 answers are noted per item — honestly, including
where we're not there yet.

## P0 — the top 5

### 1. No forced migration — and import that verifies itself
Users were auto-switched to an unfinished client; mail, calendars and shared
boxes appeared to vanish. Microsoft backed away from automatic enterprise
migration in Dec 2026; classic lives until at least 2029.
**Northbound:** one client, no forced redesigns; any future redesign is
opt-in with one-click revert. *Roadmap:* verified import (mail, calendar,
rules, signatures) with a migration report — not built yet; today there is no
Outlook importer at all.
Sources: [Microsoft Q&A](https://learn.microsoft.com/en-us/answers/questions/1377798/users-being-forced-into-outlook-for-windows-and-im) ·
[Windows Latest](https://www.windowslatest.com/2026/12/08/outlook-classic-holdouts-win-microsoft-planned-to-switch-you-to-new-outlook-without-asking-in-2027-and-it-has-now-quietly-backed-down/) ·
[WindowsReport](https://windowsreport.com/the-new-outlook-just-doesnt-cut-it-why-is-microsoft-pushing-it/)

### 2. Trustworthy local full-text search
Outlook search misses mail that exists — the #1 tracked complaint — sending
users down "rebuild the index" rabbit holes.
**Northbound:** local store is the source of truth; v1 search covers
subject/sender/body locally and offline. *Roadmap:* attachment-text indexing,
visible index scope/status ("142,302 messages indexed, up to date"),
combinable filter chips, and a "Why isn't this here?" self-diagnostic.
Sources: [HackerFriction](https://hackerfriction.org/products/microsoft-outlook.html) ·
[Microsoft Q&A](https://learn.microsoft.com/en-us/answers/questions/4735964/outlook-doesnt-return-any-result-on-search-bar) ·
[Microsoft Q&A — Mac](https://learn.microsoft.com/en-us/answers/questions/5894323/improving-search-results-why-is-advanced-search-no)

### 3. An enforced performance budget
New Outlook idles at ~490–636 MB across ~10 WebView2 processes vs classic's
~117–148 MB; 10+ second loads and hangs are routine complaints.
**Northbound:** native Rust, single process, no web wrapper; local-first
reads. *Commitment:* publish and hold a budget — <1 s cold start to inbox,
<200 ms local message open, <200 MB idle for a typical mailbox — with an
in-app performance pane to prove it. (Budget targets are commitments, not
yet measured/published results.)
Sources: [Performance testing](https://obnews.co/Index/flowNewsDetail/id/15803152.html?val=5378b996d9f9b61174957e7d87280dc0) ·
[Microsoft Q&A](https://learn.microsoft.com/en-us/answers/questions/4684350/new-outlook-use-excessive-memory-after-last-update) ·
[HackerFriction](https://hackerfriction.org/products/microsoft-outlook.html)

### 4. True offline-first, with a non-destructive Outbox
New Outlook's offline mode is partial, can't always even open offline, and
there are reports of Outbox mail disappearing on reconnect.
**Northbound:** the app *is* the local store — it opens, reads and searches
fully offline by construction. *Rule:* a queued message is a persistent
draft until the server confirms delivery; reconnect can never delete it, and
anything undelivered sits in a visible Unsent queue. (Provider send/retry
wiring is roadmap; the local guarantee is architectural.)
Sources: [Microsoft Q&A](https://learn.microsoft.com/en-us/answers/questions/4672862/why-new-outlook-email-app-cannot-be-accessed-offli) ·
[MPcTech (reported, not Microsoft-confirmed)](https://mpctech.com/resources-page-knowledge-fountain/forward-further/new-outlook-offline-mode-deleting-emails/) ·
[eM Client comparison](https://www.emclient.com/new-outlook-missing-features)

### 5. No ads. Ever.
Free Outlook shows ads at the top of the inbox — and some paying Microsoft 365
subscribers see them too, thanks to per-account entitlement detection.
**Northbound:** zero ads, sponsored listings, or house-ads disguised as mail,
on any tier, forever. If a paid tier ever exists, it sells features, never
the absence of ads.
Sources: [Microsoft product page](https://www.microsoft.com/en-my/microsoft-365/outlook/outlook-for-windows) ·
[Microsoft Q&A](https://learn.microsoft.com/en-us/answers/questions/4703999/i-have-a-microsoft-365-subscription-but-i-still-ge)

## P0/P1 — the rest of the list

### 6. Focused Inbox honesty
Outlook's Focused Inbox silently hides legitimate mail in "Other" — missed
meetings, no visible reason. **Northbound:** Focused is explainable by
design — every message carries a plain-language reason and source, both tab
counts are visible, VIPs and your sender rules are absolute, and any agent
triage over MCP is auditable. *Difference from the report's ideal:* our split
is on by default in the demo (with All one click away) because it's the
headline feature — the honesty machinery (reasons, counts, overrides) is the
non-negotiable part.
Sources: [Microsoft Q&A](https://learn.microsoft.com/en-us/answers/questions/6086986/i-am-receiving-emails-but-they-do-not-show-up-in-m) ·
[MacUncle](https://www.macuncle.com/blog/outlook-emails-disappeared-from-inbox/)

### 7. Junk-filter verdicts you can read
Outlook junk filtering fails both ways — all-legit mail junked for weeks,
repeat spam surviving "Report junk" — with no visible verdict.
**Northbound (roadmap):** every junked message gets a plain-English verdict
banner, Safe Senders is an absolute override, "Not junk" trains immediately,
and a weekly false-positives review queue tops the Junk folder.
Sources: [Microsoft Q&A](https://learn.microsoft.com/en-us/answers/questions/5865123/outlook-is-marking-all-my-emails-as-junk) ·
[Ask Leo](https://askleo.com/how-do-i-stop-outlook-com-from-putting-legitimate-messages-in-the-junk-mail-folder/)

### 8. A universal rules engine
New Outlook: server rules only, none at all for Gmail/IMAP/POP accounts, and
migrated client rules become uneditable. **Northbound (roadmap):** one rules
engine for every account type, running locally, with a visual builder,
dry-run preview, "run now on existing mail," per-rule execution logs, and
import/export. (The Focused Inbox rules + VIP list are the v1 seed of this.)
Sources: [Office Watch](https://office-watch.com/2026/new-outlook-email-rules-differences/) ·
[Microsoft Q&A](https://learn.microsoft.com/en-us/answers/questions/6006616/missing-rules-in-my-outlook)

### 9. Calendar that doesn't lie
Auto-added Teams links nobody asked for, wrong free/busy, blank scheduling
for anyone outside your tenant. **Northbound v1:** Teams links are never
added by default — they're an explicit per-event choice on M365 events
(Graph onlineMeeting); free/busy is computed across *all* your calendars in
one unified view with conflicts flagged at create time. *Roadmap:*
staleness timestamps, external scheduling polls.
Sources: [Microsoft Q&A](https://learn.microsoft.com/en-us/answers/questions/1333247/why-is-outlook-automatically-making-calendar-invit) ·
[CalendarSync](https://www.calendarsync.app/blog/outlook-calendar-showing-wrong-availability)

### 10. Privacy: direct provider connection, no cloud routing
For non-Microsoft accounts, new Outlook copies mail to Microsoft servers and
— per heise/c't testing — transmitted IMAP credentials to Microsoft.
**Northbound:** the client talks directly to your provider; credentials live
only on your device (env vars / token files in v1; OS keychain on the
roadmap); no copy of your mail ever transits or rests on our servers — there
are no Northbound servers. AI features are local/agent-driven via MCP on
your machine, off unless you connect an agent.
Sources: [Microsoft Q&A](https://learn.microsoft.com/en-us/answers/questions/4587439/does-outlook-now-force-users-to-sync-their-mail-ac) ·
[Hacker News](https://news.ycombinator.com/item?id=38280650)

### Also on the list (from the full report)
- **Dense, stable, customisable UI** (P0/P1) — compact density, customisable
  toolbar, persistent agenda pane, settings search, layout stability promise.
  Northbound v1: data-file themes + extension panels; density/toolbar are roadmap.
  [Microsoft Q&A](https://learn.microsoft.com/en-us/answers/questions/5645471/why-did-they-make-the-new-outlook-so-difficult-for)
- **Local data ownership** (P0) — PST/mbox/.eml import-export ungated,
  drag-and-drop both ways. Roadmap.
  [eM Client](https://www.emclient.com/new-outlook-missing-features)
- **Unified inbox + first-class shared mailboxes** (P1). Roadmap (v1 is
  per-account with a unified calendar only).
- **Notifications with a self-test** that names the failing layer (P1). Roadmap.
  [Microsoft Q&A](https://learn.microsoft.com/en-us/answers/questions/5352920/no-email-notifications-coming-through)
- **Sandboxed extension API** (P1) — shipped in seed form: the compiled-in
  Extension trait (panels + commands); dynamic loading is roadmap.
- **One synced store for signatures/settings + platform parity** (P1). Roadmap.
- **AI off by default, never over compose** (P1) — Northbound's AI is entirely
  agent-side via MCP; the app itself has no AI banners, no upsells, nothing
  over the compose area. Drafts an agent writes can only be sent by you.
  [Office Watch](https://office-watch.com/2025/turn-copilot-off-microsoft-365/)
- **Auth clarity + convention fixes** (P2) — no silent credential loops;
  Ctrl/Cmd+F means find. Roadmap.

## Caveats from the research
Reddit sentiment comes from a mention aggregator and press quoting Reddit,
not a primary count; extreme Mac RAM figures are competitor-sourced and used
directionally; the Outbox data-loss report is single-provider + forum thread,
reported rather than Microsoft-confirmed. Full method notes are in the
research report this digest condenses.

---

# Part 2 — The AI Features Punch List

Companion research (2026-12-10, index-based, triangulated across surveys,
vendor launches and backlash reporting): what users actually want AI to do in
email — and, just as clearly, what they don't. The consensus: **AI that
reduces reading, never AI that takes over writing/sending.** Summarising and
drafting tie as the #1 uses (47% each, 921-worker survey); every wanted
feature is wanted in draft / suggest / approve form.

## Ranked AI table

| Rank | AI feature | Priority | Demand signal | Where it lives in Northbound | Guardrail |
|---|---|---|---|---|---|
| 1 | Thread summarisation with source links (ask, decision, open items, deadline) | P0 | 47% use AI to summarise; shipped free by Gmail/Apple/Outlook | MCP agent generates; app displays | Cite a message per claim; never replace preview text by default |
| 2 | Draft replies in my voice (from sent-mail style + thread) | P0 | 47% write with AI; 35% want drafting help | MCP agent → Draft Queue (`create_draft` only) | Human sends; never invent facts/prices/dates |
| 3 | Ask-your-inbox NL search & Q&A with citations | P0 | Gmail's headline Gemini feature; Shortwave's most-praised | MCP agent (`search_messages`, `read_message`) | Answer only from retrieved mail; "not found" allowed; don't paywall basic retrieval |
| 4 | Priority triage + daily briefing as an *extra* lane | P0 | Gmail AI Inbox, Apple Priority, Superhuman splits | Shipped: Focused Inbox + `get_daily_digest` | Chronological inbox always available; show *why*; correctable |
| 5 | Auto-label / filing with plain-English, inspectable rules | P0 | Auto Labels "killer feature"; Inbox Zero/SaneBox category | MCP agent + Focus rules (inspectable in UI) | No silent filing of important mail; why-filed + undo |
| 6 | Tone / proofread / shorten / translate, difficult-message help | P1 | 46% grammar/translate, 37% tone, 38% difficult replies | MCP agent rewrites drafts | Keep the user's voice/intent; don't paywall basic proofreading |
| 7 | Follow-up & promise tracking (drafted nudges) | P1 | NeatMail, Inbox Zero Reply Zero, Boomerang | MCP agent (scheduled) | Draft the nudge only; extra friction on VIP/customer threads |
| 8 | Scheduling from email (check availability, propose times) | P1 | Shortwave/Copilot/Gmail standard feature | MCP agent (`list_events`, `create_event`) | Propose only — never auto-add or auto-send invites |
| 9 | Task/to-do extraction from mail | P1 | Gmail AI Inbox to-dos; Shortwave todos | MCP agent | Link task to source thread; no new task silo |
| 10 | Unsubscribe cleanup + bulk archive (preview-first) + cold-email blocker | P1 | Gmail Unsubscribe Hub; Inbox Zero/Clean Email | MCP agent | Preview + confirm bulk actions; never sell scan data |
| 11 | Sender screening suggestions (HEY-style Screener) | P1/P2 | HEY Screener praised | Hybrid: agent suggests, user approves | Human approves new senders; blocked senders not notified |
| 12 | AI spam/phishing defence incl. prompt-injection stripping | P1 (infra) | Universal, invisible; Gemini injection incident | Pipeline, not the generative agent | Mail is untrusted data; AI security alerts never authoritative |
| 13 | Meeting briefs (dossier before a meeting) | P2 | Copilot "Prepare for your meeting" | MCP agent | Respect sensitivity/DLP labels — exclude confidential content |
| 14 | Cross-app draft context (Drive/CRM/Slack with Sources list) | P2 | Workspace/M365 power users | MCP agent | Strict permission passthrough; show sources used |
| 15 | Smart-compose autocomplete | P2 | Low delight, high annoyance risk | In-app only, if ever | Off by default, per-feature toggle |
| 16 | Attachment auto-filing, inbox analytics, chat inbox control | P2 | Inbox Zero niche, loyal users | MCP agent | Audit log for every action; undo |

Top-5 sources: [OmniCalculator survey](https://www.omnicalculator.com/reports/ai-personality-shift) ·
[Gmail Gemini era](https://blog.google/products-and-platforms/products/gmail/gmail-is-entering-the-gemini-era/) ·
[Shortwave review](https://www.redoyou.com.au/reviews/shortwave-ai-email-zjkit) ·
[Superhuman/Shortwave/Spark comparison](https://www.toolsradar.net/best-ai-email-assistants-2026-superhuman-shortwave-spark-comparison/) ·
[Inbox Zero](https://github.com/elie222/inbox-zero)

## The non-negotiables (apply to every row)

1. **Granular opt-in** — per-feature switches, off by default, never bundled
   with non-AI features, one global "AI: Off." (Gmail's default-on Gemini
   rollout is the cautionary tale.)
2. **No training on mail** — and no human review of it; on-device/agent-side
   processing the user controls.
3. **Respect DLP / sensitivity labels** — confidential-labelled mail is
   excluded from AI access. (Microsoft confirmed in Feb 2026 that Copilot
   Chat summarised "Confidential" mail despite DLP — the enterprise
   trust-breaker. [The Register](https://www.theregister.com/software/2026/02/18/copilot-chat-bug-bypasses-dlp-on-confidential-email/4238087))
4. **Draft, never send** — no auto-send, auto-reply, auto-delete/archive, or
   auto-created calendar events without explicit per-action human approval.
   This is why Northbound's Draft Queue has no agent send path at all.
5. **Citations on summaries** — every claim traceable to a message; dates,
   amounts and names copied verbatim; "insufficient information" is an
   allowed answer. (Apple's unsourced false summaries were paused for news.)
6. **Audit log + undo** — every agent action (read, labelled, drafted,
   triaged) is logged with which agent/rule did it, and reversible.

## The do-not-want list (equally binding)

- **No default-on AI**, no buried off-switch, no forced AI price bundle
  (Microsoft 365's +43% Copilot bundle backlash:
  [PCWorld](https://www.pcworld.com/article/2581179/microsoft-follows-google-with-price-bump-forced-ai-365-bundles.html)).
  Northbound's model is bring-your-own-agent over MCP — the user already pays
  for their agent; core AI features are not paywalled here.
- **No auto-send** — only ~4% of users let AI send unreviewed.
- **No hallucinated summaries without citations** (see non-negotiable 5).
- **No prompt-injection surface** — mail bodies are untrusted data; hidden
  text is stripped (Northbound's sanitizer does this for rendering; agents
  must do the same for reasoning). A hidden white-on-white instruction made
  Gemini summaries emit a fake phishing warning in a Jul 2025 disclosure:
  [BleepingComputer](https://www.bleepingcomputer.com/news/security/google-gemini-flaw-hijacks-email-summaries-for-phishing/).
- **No nagging** — no AI banners over compose, no upsell prompts in the inbox.
  Northbound ships zero in-app AI UI chrome; agents work through MCP only.
- **No voice flattening** — drafts must sound like the user (25% say AI
  writing already sounds "less like them"); per-recipient register matters.
- **No silent replacement** — AI never replaces the chronological inbox or
  message preview text; priority is an extra lane, never the only view.

*Caveats: survey percentages come from different, mostly vendor-commissioned
surveys (OmniCalculator n=921, Grammarly n=2,000, Gartner n=5,728) — they
establish order of magnitude, not a precise league table; Reddit evidence is
largely via aggregators; pricing cited is as reported at read time.*
