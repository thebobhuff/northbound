# Northbound Settings

<!-- Settings only. NEVER put passwords, tokens or OAuth secrets in this file — secrets live in the OS keychain. -->

## Theme
- theme: Dark

## Focus Rules
- focus_senders: boss@example.com
- focus_domains: example.com
- other_senders: newsletter@deals.example
- other_domains: 
- focus_keywords: invoice, deadline
- other_keywords: newsletter, unsubscribe, sale
- other_if_automated: true
- focus_if_flagged: true

## VIP
- ada@example.com | Ada Lovelace
- boss@example.com

## MCP Permissions
- client.Claude Desktop.create_draft: allow
- server_enabled: true
- tool.delete_event: deny
- tool.send_message: deny

## Signatures
- demo/Default: |
  <p>— Demo User<br>Sent from Northbound</p>
- demo/Personal: |
  <p>— Demo</p>
- demo/Work: |
  <p>Regards,<br>Demo User, Example Corp</p>

## Accounts
- Demo Account | Demo | you@example.com

## Defaults
- contacts_drive: google
- nav_collapsed: true
- signature_default.demo: Work
