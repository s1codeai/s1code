# s1code Settings

> Interactive mockup: [prototype/settings.html](./prototype/settings.html) — open directly in a browser, interactive, covering all pages and states.
> Research basis: [research/cursor-settings.md](./research/cursor-settings.md) (UI), [research/t3code-settings.md](./research/t3code-settings.md) (setting items).

## 1. Decisions

- **UI modeled on Cursor's Agent Window**: Settings is not a modal; opening it swaps the sidebar to settings navigation, with a content column up to 680 px wide on the right; Back or Esc returns to the previous conversation. Each page has a "page title + description" followed by groups; group titles sit outside cards, cards have a light-gray rounded background with no border, each row has a title + gray description on the left and a control on the right, and rows are separated by inset 1px dividers.
- **Settings filtered from T3 Code**: Because the core matches T3, the Agents (Provider) page largely adopts T3's fields; keep only items that already have corresponding functionality in s1code or take effect immediately with backend support added in this pass.
- **Out of scope**: themes & color palettes, sidebar misc options, snapshots, voice, devices, browser, preview windows; Git copy generation & Worktree settings (s1code does not have these features yet); custom shortcut recording (read-only list first). Existing Light / Dark / Follow System stays as-is and is not expanded into a theme system.
- **Single ink accent**: toggled-on switches use an ink track rather than Cursor's blue; colors are reserved for status indicators only (green for ready, amber for not logged in, red for not installed).

## 2. Entry Points

| Trigger | Behavior |
| :--- | :--- |
| "Settings" at the bottom of the sidebar | Opens Settings on the last visited page (default: General) |
| `⌘,` | Same as above; pressing `⌘N` inside Settings closes Settings and starts a new conversation |
| Back, Esc | Returns to the previous screen; when the search box has text, Esc clears the search first |
| Narrow viewport (`< 600`) | Shows the navigation list first; selecting an item enters the page, with top-left returning to navigation |

A search box at the top of navigation filters matching settings into a list on the right; clicking any result jumps to its page.

## 3. Pages & Settings

Storage column: **Client** stores values in NSH `Storage` under `prefs` (alongside existing `locale` and `theme`), affecting only this device; **Daemon** stores values in `~/.s1code/settings.json`, applying to all clients connected to that Daemon and syncing via `settings_changed` events on the environment stream.

Defaults are defined in code and not duplicated here: see `app/src/features/settings/prefs.ts` for client preferences and `crates/s1-protocol/src/settings.rs` for Daemon settings.

### 3.1 General

| Setting | Control | Storage | Effect |
| :--- | :--- | :--- | :--- |
| Language | Dropdown: English / 简体中文 / Follow system | Client | Interface language |
| Theme | Segmented: Follow system / Light / Dark | Client | Appearance |
| Time format | Dropdown: Relative / 12-hour / 24-hour | Client | Timestamps below replies and in the Archived list; includes date when not today |
| Approval requests | Toggle | Client | Sends a system notification for new approvals when the window is in the background |
| Finished chats | Toggle | Client | Sends a notification when a main conversation transitions from running to completed or failed while in the background; clicking opens that conversation |
| Confirm before archiving | Toggle | Client | Prompts for confirmation before archiving via sidebar hover button, context menu, or top-bar overflow menu |
| Confirm before deleting | Toggle | Client | Prompts for confirmation before deleting on the Archived page |

### 3.2 Agents

One card per Agent. The first row shows name, status dot + status + version, and enable toggle; when disabled, the remaining rows collapse.

| Setting | Control | Storage | Effect |
| :--- | :--- | :--- | :--- |
| Enabled | Toggle | Daemon | When disabled, stops probing and hides from the new-chat Agent menu; creating a thread returns `agent_disabled`; sending a message in an existing thread fails that turn |
| Executable | Path input (saves on blur or Enter) | Daemon | Overrides `command` in `agents.toml` with `~` expansion; used identically for probing and launching |
| Config directory | Path input | Daemon | Sets `CLAUDE_CONFIG_DIR` for Claude and `CODEX_HOME` for Codex |
| Launch arguments | Text input | Daemon | Split into argv using shell rules: appended at the end of the CLI for Claude, and after `app-server -c thread_unload_delay_secs=0` for Codex; rejected on unmatched quotes |
| Environment variables | Key-value list (add/remove) | Daemon | Layered on top of the login shell environment and `env` from `agents.toml`, overriding matching keys; keys must be valid variable names |
| Status | Hint + Check now | — | Shows last checked time when ready; suggests `claude /login` or `codex login` when not logged in; suggests installing or specifying a path when not installed |
| Check interval | Dropdown: 1 / 5 / 15 / 30 / 60 min | Daemon | Background probe period; changing it immediately reschedules at the new interval |
| Check all agents | Button | — | Calls `agent.refresh` and returns once probing finishes |

When launch configuration changes (enabled, executable, config directory, launch arguments, environment variables): the Daemon clears the Agent's probe result (showing "checking") and immediately re-probes; idle conversations disconnect their driver immediately so the next message launches with the new config and resumes the existing session (Claude `--resume`, Codex `thread/resume`); running conversations disconnect after the current turn finishes. Codex's shared `app-server` swaps to a fresh process once launch config changes and no sessions are busy.

### 3.3 Models

One group per enabled Agent, followed by its model list.

| Setting | Control | Storage | Effect |
| :--- | :--- | :--- | :--- |
| Default model | Dropdown: Agent default + visible models | Daemon | Used when a new conversation does not specify a model; Claude passes `--model`, Codex passes `model` in `thread/start` and `turn/start` |
| Reasoning effort | Dropdown: Agent default + efforts supported by the model | Daemon | Used when unspecified in a new conversation; Claude passes `--effort` (`low` / `medium` / `high` / `xhigh` / `max`), Codex passes `turn/start.effort` and `collaborationMode.settings.reasoning_effort` |
| Fast mode (Claude) | Toggle | Daemon | Adds `"fastMode": true` to `--settings` |
| Speed (Codex) | Dropdown: Standard + service tiers from catalog | Daemon | Passed as `turn/start.serviceTier` |
| Model list | Search box + per-row toggle | Daemon | Stored in `hidden_models`; hidden models do not appear in the composer or new-chat model menus |
| Custom models | Type a model ID in the search box and press Enter or click Add | Daemon | Stored in `custom_models`, merged with the catalog, removable; IDs cannot contain whitespace |

Model catalogs: Claude lists the CLI aliases (`opus`, `fable`, `sonnet`, `haiku`, tracking the latest versions) from the `models` of the `initialize` response its probe already sends, named after the display name the CLI reports with a `Claude` prefix (`Claude Opus 5.5`), with per-model efforts and fast mode; when that probe fails it falls back to the bare aliases without versions. Codex calls `model/list` during probing to obtain display names, supported efforts, default effort, and service tiers.

Speed and Fast mode are Agent-level settings; changes take effect on the next turn of every conversation.

### 3.4 Chat

| Setting | Control | Storage | Effect |
| :--- | :--- | :--- | :--- |
| Default agent | Dropdown | Daemon | Preselected on the new-chat screen; workspace-specific default Agent takes precedence; falls back to the first available Agent if unset |
| Default permissions | Dropdown: Ask each time / Auto-edit / Auto-review / Full access | Daemon | Preselected on the new-chat screen; also used when `thread.create` omits permissions |
| Send with | Segmented: Enter / ⌘ Enter | Client | Composer submit key; in Enter mode `⇧Enter` inserts a newline, in `⌘ Enter` mode `Enter` inserts a newline |
| Messages while working | Dropdown: Queue / Steer | Daemon | Queue: waits for the current turn to finish then sends as a new turn; Steer: immediately delivers additional input into the active turn (writes to stream-json for Claude, `turn/steer` for Codex). Composer placeholder updates accordingly |

### 3.5 Workspaces

Lists all workspaces: name, single-line path, default Agent dropdown, and overflow menu (Rename, Reveal in Finder, Remove). "Add workspace" in the top-right opens the system folder picker. Removing always asks for confirmation, noting that conversations inside will be deleted while the folder on disk stays untouched.

### 3.6 Archived

Archived conversations in reverse chronological order: title, workspace · time, Restore, and Delete. Deleting stops the driver and deletes the conversation along with its events, items, queue, and approvals; child conversations are kept and detached from their parent.

### 3.7 Shortcuts

Read-only: `⌘N` new chat, `⌘K` search, `⌘,` settings, `⌘B` show or hide the sidebar, `⌘[` back, `⌘]` forward, `Esc` dismiss; send and newline keys reflect "Send with."

### 3.8 Environment

Daemon on this Mac: online status, version, PID, uptime, Restart daemon (terminates the process; the active session automatically restarts it and catches up); data directory, settings file, database, log file (when present), and socket—each copyable and revealable in Finder; login shell `PATH`; "Keep awake while agents run": holds `caffeinate -i -w <pid>` whenever any conversation is running or awaiting approval, releasing it once all stop.

### 3.9 About

Versions of s1code, Daemon, protocol, and each Agent; Copy diagnostics copies versions, data directory, and Agent statuses to the clipboard.

## 4. Composer Changes

- Model menu: Agent default + visible models; selection writes to the conversation's `model_id`.
- Reasoning effort menu: shown only when the active model offers effort choices; selection writes to the conversation's `effort`; switching to a model that does not support the current effort resets it to default.
- The new-chat screen has the same model and effort menus, initialized from the Models page; the Agent menu lists only enabled Agents.

## 5. Protocol & Backend

Operations live in `crates/s1-protocol/src/ops.rs`, the `settings_changed` event in `event.rs`, and the `Settings` struct and defaults in `settings.rs`. Semantic rules:

- `settings.update` replaces entries per Agent; entries matching defaults are omitted from disk, so `settings.json` only stores user overrides.
- Validation failures return `invalid_params` (with `field`) or `agent_not_found`.
- Setting changes broadcast to all clients via `settings_changed` on the environment stream; the environment snapshot also includes `settings`.
- Empty strings in update parameters mean clear: conversation `model_id` and `effort`, and workspace default Agent.
- If the file is corrupted, the Daemon starts with defaults and renames the original file to `settings.json.invalid`.
- `agents.toml` remains valid; values in `settings.json` take precedence.

```json
{ "defaults": { "agent_id": "codex", "follow_up": "steer" },
  "agents": [{ "agent_id": "claude", "launch_args": "--fallback-model sonnet" }] }
```

## 6. Components

Settings pages live in `app/src/features/settings/`, setting rows and cards in `app/src/ui/Setting.tsx`, and confirmation dialogs in `app/src/features/shell/confirm.tsx`.

## 7. Testing

Daemon-side real-server integration tests live in `crates/s1-daemon/tests/settings.rs`, headless frontend tests in `app/App.test.tsx`; screenshots use `scripts/shots.sh settings` (see [DEVELOPMENT.md](./DEVELOPMENT.md) §6.4).
