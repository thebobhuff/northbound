# Contributing to Northbound

- `cargo check --workspace` and `cargo test --workspace` must pass; CI runs both.
- **Read [AGENTS.md](AGENTS.md) first** — especially the MCP parity rule:
  every app capability needs an equivalent MCP tool in the same change.
- No credentials in code or fixtures (env-var names / token files only).
- Themes are the easiest first PR: copy a file in `themes/`, tweak hex
  values, include a screenshot.
- Extensions: implement the `Extension` trait and register it.
- Keep PRs small, and be honest about what is stubbed vs. working.
