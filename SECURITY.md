# Security Policy

## Supported versions

Only the latest commit on `main` receives security fixes.

## Reporting a vulnerability

Please **do not open a public issue** for security problems. Report them privately through
[GitHub Security Advisories](https://github.com/sonnh96/waifu-desktop/security/advisories/new).

Include what you found, how to reproduce it, and its impact. You can expect an acknowledgement within 7 days. Please
allow time for a fix before disclosing publicly.

## How the app handles your data

### API keys

- Keys can come from an environment variable (`api_key_env`, recommended) or be stored in `config.toml` (`api_key`),
  for example when saved from **⚙ AI & API key settings**. A key in the file takes precedence.
- `config.toml` lives in your user config folder, never in the repository. On macOS and Linux the app writes it with
  permissions `0600` (readable only by your account). On Windows it inherits the permissions of `%APPDATA%`.
- The key is stored in **plain text**. Anyone with access to your user account can read it. Use an environment
  variable or a key with a spending limit if that is a concern.
- The key is only sent to the `base_url` you configured. Switching provider in the settings panel clears the key field
  so it is not sent to a different provider.
- Never commit `config.toml`, paste it into issues, or share screenshots with the key visible (the settings field is
  masked unless you tick **Show key**).

### Network traffic

The app makes network requests **only** to the configured LLM endpoint, and only when you send a chat message. Each
request contains the character's system prompt and the recent conversation (`history_limit` messages). There is no
telemetry, analytics, or update check. With a local server (Ollama, LM Studio…) nothing leaves your machine.

Conversations are kept in memory only and are discarded on quit or **Clear conversation**.

### Local files

- `WAIFU_LOG_IME=1` writes keyboard input-method events to stderr. Redirected to a file (e.g. `ime.log`) it contains
  what you typed. Review and redact it before sharing; `ime.log` is in `.gitignore`.
- Custom characters are loaded from your config folder. A `character.toml` can change the persona (system prompt), so
  only install characters from sources you trust.

### Click-through and window behavior

The app reads the cursor position to decide when transparent areas should let clicks pass through. It does not read
other windows' contents, take screenshots, or synthesize input.
