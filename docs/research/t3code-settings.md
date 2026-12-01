# T3 Code Settings Research

Evidence date: 2026-12-01. The open-source `main` shallow clone is pinned at `f072e60e3d7313169d2ab5bafbafc06bbc0673bb`. The local T3 Code (Beta) bundle version is `0.1.13`; `Contents/Resources/app.asar` was unpacked to inspect `apps/server/dist/client/assets` and the server bundle. Findings for the installed app are based on actual bundle contents—version numbers alone do not prove correspondence to a public tag. The UI was neither launched nor driven, and user setting values were not read. s1code comparisons reference `docs/ARCHITECTURE.md:339` and current driver source code.

## Entry Points, Order, and Counts

Desktop menu **Settings…**, macOS shortcut **⌘+,**, other desktop platforms **Ctrl+,**, or via workspace settings entry. Route is `/settings`, redirecting to `/settings/general` when no sub-route is specified. In-settings search uses **/** or **⌘/Ctrl+F**. See `apps/desktop/src/window/DesktopApplicationMenu.ts:252` for the desktop menu and `apps/web/src/routes/_chat.settings.tsx:222` for the redirect.

| Sidebar Group | Order |
|---|---|
| Preferences (hidden title) | General → Appearance → Chat → Diffs & pull requests → Keybindings → Voice → SnapShots |
| Agents | Providers → Threads → Browser → Devices → Scheduled tasks |
| Code | Projects → Source control & issues → Worktrees |
| Connections | Environments → Sharing & access → Secrets |
| More (hidden title) | Maintenance → Labs → About → Archive |

Both builds have **22 sidebar entries**; Secrets requires the connected environment to support secret providers, so 21 is common in practice. Diagnostics and Open source licenses are entered from Maintenance and About respectively. Counting route files directly would also include subpages and redirects. Below is a row-by-row comparison of **173 static settings search index entries**, of which **171** match the installer bundle index. Entries include section anchors, read-only statuses, and action buttons. Dynamic instances, per-command keybindings, and model capabilities are data-driven, so total control count varies by environment. Static index comparison found no installer-only items. The open-source index additionally contains `mcp-url` and `sidebar-row-layout`; this difference only proves a search-entry difference, as on-page controls do not map 1:1 to index entries.

Open-source entry points: `apps/web/src/components/settings/settingsSearch.ts:99`, `apps/web/src/components/settings/SettingsSidebarNav.tsx:96`. Installer evidence: `settingsSearch-x0nNMZmd.js:1`, `_chat.settings-HSK2JkV-.js:2`. Public source at pinned commit: [T3 Code main source](https://github.com/pingdotgg/t3code/tree/f072e60e3d7313169d2ab5bafbafc06bbc0673bb).

## Persistence and Scopes

| Shorthand | Location & Purpose | Source |
|---|---|---|
| Client | Electron uses `client-settings.json` under the T3 state directory. Web persists under key `t3code:client-settings:v1`. Client preferences are read/written through the settings hook. Chromium `~/Library/Application Support/t3code-v2/` holds Preferences, Local/Session Storage, and caches as the browser profile directory | `apps/desktop/src/app/DesktopEnvironment.ts:202`, `apps/desktop/src/settings/DesktopClientSettings.ts:77`, `apps/web/src/hooks/useSettings.ts:1` |
| Desktop | `desktop-settings.json` in the same directory; desktop shell, updates, and related settings | `apps/desktop/src/settings/DesktopAppSettings.ts:392` |
| Server | Defaults to `~/.t3/userdata/settings.json`; actual root varies by environment and run mode. The server decodes, backfills defaults, and publishes effective settings; clients update via `server.updateSettings`, and the server persists and broadcasts via the change stream (`apps/server/src/ws.ts:2947`, `apps/server/src/serverSettings.ts:1622`). Project overrides live in fields such as `projectSettingsOverrides[projectId]` | `apps/server/src/config.ts:150`, `apps/server/src/serverSettings.ts:970`, `packages/contracts/src/settings.ts:1269` |
| Workspace | `t3.json` in a project checkout declares shared project config; some settings resolve along project override → environment default → repo config or built-in fallback depending on field (e.g., submodules defaults to repo config, then falls back to `recursive`) | `packages/shared/src/projectSettings.ts:1`, `packages/contracts/src/settings.ts:1597` |
| Keybindings | `keybindings.json` in the same environment state directory | `apps/server/src/config.ts:162` |
| SQLite | State database `statev2.sqlite` stores runtime state such as projects, threads, and sessions. Global settings schemas map to JSON files | `apps/server/src/config.ts:154` |
| Secrets | Schema-annotated secrets are stored in a separate server secret store; clients receive only configured status. Reference values can be resolved by configured secret providers | `packages/contracts/src/settings.ts:698`, `apps/server/src/settingsSecrets.ts:1` |

## Core Settings Comparison

Additional installer evidence for provider forms: `ProviderSettingsForm-DNiD_SbK.js:1`, `network-DUK9MIbu.js:1`, and server `model-BI7kj950.mjs`.

In the Source column, `S` denotes `packages/contracts/src/settings.ts` and `UI` denotes `apps/web/src/components/settings/`. Every row in this table exists in open-source `main`; see the end of this document for the static installer index comparison. All boolean toggles take on/off values.

| Group | Key | UI Label | Control | Values & Default | Storage | Effect | Source | Open Source | s1code Status / Backend Changes |
|---|---|---|---|---|---|---|---|---|---|
| General | notificationMode | Thread notifications | Dropdown | off / notifications / sound / notifications-and-sound, default off | Client | Thread state events trigger system notification or sound | S:280, 425; UI NotificationSettings.tsx:83 | Yes | Use existing thread events; client handles permissions, focus suppression, and deduplication |
| General | inAppNotificationsEnabled | In-app notifications | Toggle | false | Client | In-app notifications | S:428 | Yes | Client subscribes to events |
| General | language | Language | Dropdown | locale code or system, default en | Client | i18n | S:627 | Yes | Client |
| General | timestampFormat | Time format | Dropdown | locale / 12-hour / 24-hour, default locale | Client | Timestamp formatting | S:75, 597 | Yes | Client |
| General | confirmThreadDelete | Delete confirmation | Toggle | true | Client | Confirm before deleting a chat | S:495 | Yes | Keep delete protocol; add client preference |
| General | confirmThreadArchive | Archive confirmation | Toggle | false | Client | Confirm inline archive action | S:493 | Yes | Client |
| General | confirmThreadUnpin | Unpin confirmation | Toggle | false | Client | Confirm unpin action | S:496 | Yes | Out of scope for s1code (sidebar misc) |
| General | confirmTerminalClose | Terminal close confirmation | Toggle | true | Client | Confirm before closing terminal | S:494 | Yes | Client |
| General | confirmQuit | Quit shortcut | Dropdown | direct / hold / double-click, default hold | Client | Desktop shell intercepts quit shortcut | S:288, 490 | Yes | Client |
| Chat | sendShortcut | Send shortcut | Dropdown | enter / mod-enter-multiline / mod-enter, default enter | Client | Single-line and multiline send behavior; Shift+Enter inserts newline | S:544 | Yes | Client |
| Chat | followUpBehavior | Follow-up behavior | Dropdown | queue / steer, default steer | Client | Queue or send as steering while current turn runs | S:547 | Yes | Verify each driver's capability and expose over protocol; show options only when queue/steer is supported |
| Chat | composerRichTextEnabled | Rich text composer | Toggle | true | Client | Editor rendering and interaction | S:543 | Yes | Client |
| Chat | toolCallVisibility | Tool calls in chat | Dropdown | showAll / hideSuccessful / hideAll / zen, default showAll | Client | Filter rendered tool items by status | S:371, 559 | Yes | Normalized tool items already exist; wire in client |
| Chat | showSkillsInSlashMenu | Show skills in slash menu | Toggle | true | Client | Filter slash menu | S:554 | Yes | Depends on provider skill-listing capability |
| Chat | screenReaderAnnouncements / screenReaderWindowTitle | Screen reader announcements / window title | Dropdown / Toggle | status / messages / everything, default status; title default false | Client | Control assistive announcements and window title | S:562 | Yes | Client |
| Diffs | diffLayout | Diff layout | Dropdown | stacked / split, default stacked | Client | Switch between stacked and split diff layouts | S:79, 499 | Yes | Diff data already exists; client |
| Diffs | diffColorScheme | Diff colors | Dropdown | red-green / blue-orange, default red-green | Client | Addition/deletion colors | S:429 | Yes | Client |
| Diffs | diffIgnoreWhitespace | Hide whitespace changes | Toggle | true | Client | Ignore whitespace-only changes | S:498 | Yes | Client display; add request option if daemon produces filtered diffs |
| Diffs | diffFilesCollapsed | Default diff file state | Dropdown | true → Collapsed, false → Expanded | Client | Initial expanded state of diff files | S:497 | Yes | Client |
| Diffs | proactivePanelsEnabled / pullRequestLinksOpenInApp | Open pull requests and changes panels proactively / Open pull requests in T3 Code | Toggle | false / true | Client | Open changes/PR panels automatically; choose PR link target | S:540, 553 | Yes | Client |
| Threads | defaultModelSelection / fallbackModelSelection | Model / Fallback model | Model picker | null / null; explicit value includes instanceId, model, options | Server/Project | Default model for new threads; fallback is a separate setting | S:1501; UI ProjectDefaultsSettings.tsx:144 | Yes | Per-turn model selection exists; need to persist defaults/overrides and handle unavailable instances |
| Threads | defaultRuntimeMode | Permissions | Dropdown | approval-required / auto-accept-edits / auto / full-access, default full-access | Server/Project | Permission mode for new threads, mapped by driver | S:1506; packages/contracts/src/providerPolicy.ts:25 | Yes | Three tiers exist; missing default persistence and `auto` tier |
| Threads | defaultThreadEnvMode | Workspace | Dropdown | Unset inherits `t3.json`, ultimately `local`; optional `worktree` | Server/Project | Choose direct checkout vs. worktree | S:1597; UI ProjectDefaultsSettings.tsx:229 | Yes | Workspace strategy exists; add project default |
| Threads | responseStreamingMode | Response streaming | Dropdown | turn / paragraph, default paragraph | Server | Delivery strategy for incremental agent output | S:1446 | Yes | Streaming exists; add mode-based aggregation |
| Threads | sidebarAutoSettleAfterDays / sidebarAutoSettleOnMerge / sidebarAutoSettleKeepPullRequests | Auto-settle inactive threads / Auto-settle merged threads / Keep threads with a PR | Number & Toggle | 7 days / true / false | Server | Auto-settle threads based on inactivity and PR state | S:107, 1526, 1565 | Yes | Out of scope for s1code (sidebar misc) |
| Threads | snoozePresets / snoozeLimitedThreads / autoResumeLimitedThreads | Snooze options / Snooze until limits reset / Resume after usage limits | List / Toggle | 1 h, 3 h, today 18:00, tomorrow 09:00, Monday 09:00 / false / false | Server | Restore threads when usage limits reset or snooze expires | S:136, 1533 | Yes | If quota recovery is added, add reset events and persisted jobs; skip manual sidebar snooze |
| Threads | addProjectBaseDirectory / ghqCloneLayout | Add project starts in / Clone into host folders | Path / Toggle | empty / false | Server | File picker starting path and `host/owner/repo` clone layout | S:1607 | Yes | Add environment default path and clone directory rules |
| Threads | textGenerationModelSelection / threadTitleInstructions | Text generation model / Thread title instructions | Model picker / Text | Codex gpt-6-luna, low / empty | Server/Project | Dedicated model for lightweight text generation like titles | S:1610; packages/contracts/src/model.ts:140 | Yes | Recommend unified text-generation config and overrides |
| Source control | defaultAutoPull / projectAutoPullOverrides | Automatically pull | Dropdown/Toggle | false / empty map | Server/Project | Auto-pull in eligible workspaces | S:1491; UI ProjectDefaultsSettings.tsx:448 | Yes | Git scheduling, branch state, and failure events |
| Source control | sourceControlWritingStyle / sourceControlWriterModelSelection | Commit and pull request writing / Source control writer model | Text/Model picker | empty object / null; unset inherits general text-gen model | Server/Project | Pass instructions and diff to text generator to produce commit/PR drafts | S:1104, 1631; UI SourceControlWritingSettings.tsx:1 | Yes | Add generation API, project prompts, and model selection |
| Source control | removeAgentCreditsOnMerge / pullRequestMergeMethod | Remove agent credits when merging / Default merge method | Toggle/Dropdown | false / null; merge, squash, rebase constrained by repo capabilities | Server/Project | Choose merge strategy and handle generated attribution | S:1630, 1643 | Yes | Wire merge command and project defaults |
| Source control | reviewGuidesEnabled / reviewGuideModelSelection / reviewGuideInstructions | Review guides / Review guide model / Review guide instructions | Toggle/Picker/Text | false / null / empty | Server/Project | Generate review guides | S:1637 | Yes | P2; reuse text generation and diff reading |
| Worktrees | worktreesDirectory | Worktree location | Path | Empty means `worktrees` under T3 home | Server | Target directory for new worktrees; records previous roots for recognition | S:1440; apps/server/src/config.ts:166; apps/server/src/worktreesDirectory.ts:12 | Yes | Worktrees exist; add persistent root setting and legacy root recognition |
| Worktrees | newWorktreesStartFromOrigin | Start from remote | Toggle | true | Server | Base new worktrees on remote ref | S:1599; UI WorktreesSettings.tsx:52 | Yes | Remote-start capability exists in workspace strategy; add default |
| Worktrees | worktreeSubmodules | Submodules | Dropdown | recursive / top-level / none; unset inherits project, ultimately recursive | Server/Project | Initialize submodules per mode after creation | S:1604; UI ProjectDefaultsSettings.tsx:609 | Yes | Add strategy enum and pass to git checkout/worktree flow |
| Worktrees | branchNamingMode / branchNamePrefix / branchNameInstructions | Worktree branch naming | Dropdown / Text / Text | static / t3 / empty | Server/Project | `static` / `semantic` / `custom` controls fixed prefix or generated branch names | S:1625; UI BranchNamingSettings.tsx:1 | Yes | Reuse naming/generation service; check Git ref collisions |
| Worktrees | worktreeCleanup / storageCleanup.worktree* | Worktree cleanup / Keep worktrees with local changes | Policy editor | null inherits, off or custom; retention days default null; on-merge/on-delete/unchanged toggles default false; local protection default `uncommitted-changes` (options: `any-local-files`, `tracked-changes`) | Server/Project | Cleanup job evaluates lifecycle, Git state, and protection options | S:1200, 1395, 1439 | Yes | Add retention policy, scanner, deduplication, and cleanup reporting |
| Worktrees | fastWorktreeCheckout | Fast worktree checkout | Toggle | false, macOS beta | Server | Clone files from a cached checkout | S:1442 | Yes | Deferrable; requires dedicated cache and invalidation policy |
| Maintenance | automaticGitFetchInterval | Git fetch interval | Seconds | 30 s | Server | Periodically refresh remote branch state | S:1145, 1572 | Yes | Add configurable scheduler |
| Maintenance | enableProviderUpdateChecks / continueThreadsAfterServerUpdate / keepAwakeWhileAgentsWork | Provider update checks / Continue threads after restarts / Keep awake while agents work | Toggle | true / true / true | Server | Control CLI update checks, post-restart continuation, and sleep prevention while running | S:1452 | Yes | Native session resume exists; implement auto-continue, update checks, and power assertion separately |
| Maintenance | backgroundActivity / backgroundActivityProfile | Background activity | Policy editor | Uses built-in power profile | Server | Foreground state and power source decide whether periodic jobs may run | S:1176, 1570 | Yes | Unify health, Git, and background scheduling policies |
| Labs | promptSuggestionsEnabled | Suggest next prompt | Toggle | false | Server | Immediate on Codex; takes effect on next restart for Claude | S:1564; ClaudeAdapterV2.ts:2741 | Yes | Add capability probing and suggestion events |

## Provider Settings and Transport

The Providers page is scoped by environment and instance. The instance envelope is `providerInstances[id]`, containing `driver`, `displayName`, `accentColor`, `enabled`, `environment`, `usageAccess`, and driver-specific `config`. Two instances of the same driver can hold independent configs. Model options live in `ModelSelection.options` on sessions and new-thread defaults; supported options come from the catalog and follow a separate lifecycle from instance config.

| Group | Key | UI Label | Control | Values & Default | Storage | Effect | Source | Open Source | s1code Status / Backend Changes |
|---|---|---|---|---|---|---|---|---|---|
| Instance | displayName / accentColor / enabled | Name / Accent color / Enable | Text / Color / Toggle | Name and color optional; built-in drivers enabled | Server | Change instance display and availability | packages/contracts/src/providerInstance.ts:79; UI ProviderInstanceCard.tsx:1 | Yes | `agents.toml` has name/id; add enable/disable API. Accent color is cosmetic and out of scope for s1code |
| Instance | environment | Environment variables | Key-value list | Omitted means no override; each row may be marked sensitive or reference a secret | Server (sensitive values stored separately) | Merged into instance subprocess env; probing and real runs share effective config | packages/contracts/src/providerInstance.ts:43, 64, 79; UI ProviderSettingsForm.tsx:1 | Yes | `agents.env` exists; add precedence order, masked read/write, secret refs, and per-instance restart |
| Instance | usageAccess | Usage access | Auth action | allowed / denied; unset means not yet asked | Server | Control reading local provider usage logs and login state | packages/contracts/src/providerInstance.ts:74 | Yes | Requires dedicated consent and collector if building a usage dashboard |
| Claude / Codex | config.binaryPath | Binary path | Text | Trimmed; empty falls back to `claude` / `codex` | Server | Same executable used for probing and live launch | S:746, 825 | Yes | `agents.toml` command exists; add editing, validation, and refresh |
| Claude | config.homePath | CLAUDE_CONFIG_DIR path | Path | Empty inherits env, ultimately `~/.claude` | Server | Expands `~`; custom dir passed as `CLAUDE_CONFIG_DIR` | S:839; apps/server/src/provider/Drivers/ClaudeHome.ts:17 | Yes | `agents.env.CLAUDE_CONFIG_DIR` works; add dedicated field and precedence |
| Codex | config.homePath / config.shadowHomePath | CODEX_HOME path / Shadow home path | Path | Both default empty; regular home falls back to `~/.codex` | Server | Effective home passed via `CODEX_HOME`; shadow separates account auth while sharing applicable state and adjusting launch config | S:760; apps/server/src/provider/Drivers/CodexDriver.ts:198; CodexHomeLayout.ts | Yes | `agents.env.CODEX_HOME` works; multi-account home isolation needs design |
| Codex | config.setupMode | Use existing / managed | Guided flow | existing / managed; optional when unconfigured | Server | Diverges between existing CLI/login and T3-managed install or login | S:748; UI CodexSetupSection.tsx:1 | Yes | Local CLI and login probing exist; managed install/login would be separate work |
| Claude / Codex | config.launchArgs | Launch arguments | Arg editor | String, empty | Server | Claude parses into SDK fields + `extraArgs`; Codex parses and appends as individual argv entries | S:777, 850; ClaudeAdapterV2.ts:2640; apps/server/src/provider/codexLaunchArgs.ts:6 | Yes | Needs `Vec<String>` or equivalent wired into both drivers, consumed identically by probes |
| Claude / Codex | config.customModels | Models / Custom models | List | `[]`; user enters model IDs and optional capabilities | Server | Merged with probed catalog; selected values populate model fields | S:784, 846; UI ProviderModelsSection.tsx:1 | Yes | Model selection and probing exist; missing merging, capability validation, and persistent editing |
| Claude / Codex | favorites / providerModelPreferences | Model favorites, ordering, hiding | Interactive list | Server `null` means unmigrated; client initializes `[]` / `{}` | Server + legacy client | Filter and sort model picker | S:386, 531, 1433 | Yes | Model catalog exists; add settings |
| Claude | config.autoCompactWindow | Auto-compact after | Text | Empty uses Claude default; otherwise 100000–1000000 tokens | Server | Passed via SDK `settings.env` as `CLAUDE_CODE_AUTO_COMPACT_WINDOW` | S:861; ClaudeAdapterV2.ts:2717 | Yes | `agents.env` can pass env var; dedicated field requires merging SDK settings |
| Claude | config.idleCompaction / idleCompaction | Compact idle threads | Dropdown | Instance `default`; global `onReturn` / `beforeCacheExpires` / `off`; legacy toggle default `false` | Server | Environment default overridable per instance; schedules compaction after prolonged idle above threshold | S:795, 874, 1529, 1772 | Yes | Needs idle scheduling, context metering, and compaction lifecycle |
| Claude | ModelSelection.options.effort / thinking | Effort / Thinking | Model picker | Declared per model; `Default` lets Claude choose; thinking capability varies by model | Thread state / env or project default | SDK `effort`, `thinking`, `settings`; updates effort live where supported; toggling thinking or clearing effort restarts session | ClaudeAdapterV2.ts:2441, 2742, 14238; ClaudeModelCatalog.ts:217 | Yes | Uses adaptive summaries; missing per-turn params, dynamic capabilities, and restart policy |
| Claude | ModelSelection.options.fastMode | Fast mode | Model picker toggle | Declared per model; unset keeps current setting | Thread state / env or project default | SDK flag settings; updatable on live session | ClaudeAdapterV2.ts:2454, 14238 | Yes | Add model capability and equivalent SDK control |
| Codex | ModelSelection.options.reasoningEffort | Reasoning | Model picker | `supportedReasoningEfforts` from `model/list`, defaulting to catalog `defaultReasoningEffort` (T3 overrides a few models) | Thread state / env or project default | `turn/start.effort`; Plan mode `settings.reasoning_effort` stays aligned | apps/server/src/provider/CodexProvider.ts:262; CodexAdapterV2.ts:983, 1045 | Yes | Wire currently hardcodes effort for a few models; needs to accept and validate user choice |
| Codex | ModelSelection.options.serviceTier / legacy fastMode | Service Tier | Model picker | Standard + catalog tiers, compatible with legacy `additionalSpeedTiers`; effective value may come from `config.toml` | Thread state / env or project default | `turn/start.serviceTier`; active sessions use `thread/settings/update`; omitted on shared subscription paths | CodexProvider.ts:277, 430, 823; CodexAdapterV2.ts:986, 8664 | Yes | Add capability metadata, field, and compatibility handling |
| Claude / Codex | defaultRuntimeMode | Permissions | Dropdown | Four tiers; see table below | Server/Project/Thread | Claude SDK `permissionMode`; Codex JSON-RPC permission fields | packages/contracts/src/providerPolicy.ts:25; ClaudeAdapterV2.ts:3908; CodexAdapterV2.ts:868 | Yes | Three tiers exist; need `auto` tier and default persistence |
| Provider advanced | providerHealthRefreshInterval | Health check interval | Seconds | Default 300 s | Server | Scheduled refresh of CLI, auth, and available models; supports manual refresh | S:1146, 1577; UI ProviderSettingsPanel.tsx | Yes | 5-minute probe exists; add configurable interval and manual trigger |
| Provider | Status (derived) | Provider status / Refresh provider status | Status & button | Version, availability, login status, capabilities updated by probe | Aggregated state; credentials remain in provider or secret store | Claude version + SDK init; Codex ephemeral `app-server` reads account and models | apps/server/src/provider/ClaudeProvider.ts:696, 817; CodexProvider.ts:763, 990 | Yes | Probe and `AgentInfo.status` exist; can add version, error details, and capability list |
| Provider | textGenerators / usageLimitSources | Text generators / Usage providers | Dynamic instance list | `{}` / `{}` | Server (secrets stored separately) | Dedicated text-gen service, HTTP usage sources, or CLIProxyAPI hub | S:1659; `_chat.settings.providers-CEsjrXd8.js:1` | Yes | Deferred; text generation can initially reuse the two existing drivers |

### Command and Message Boundaries

- **Claude Code.** Open-source `main` calls the Claude Agent SDK from `ClaudeAdapterV2`. The driver resolves the executable and environment, and the adapter maps the model to an API model ID, passing `pathToClaudeCodeExecutable`, `env`, `model`, `effort`, `thinking`, `permissionMode`, etc. to the SDK. Extra flags `--add-dir`, `--plugin-dir`, `--settings`, and `--append-system-prompt` undergo specialized conversion, while remaining flags pass through `extraArgs`. T3 appends fragments to the SDK system prompt during initialization. s1code currently launches the CLI directly with `--output-format stream-json --input-format stream-json`, `--model=…`, `--permission-mode=…`, and `--resume=…`. When adding options, re-verify the actual argv or control messages produced by the SDK. Compare `ClaudeAdapterV2.ts:2638` (open-source SDK call) and `crates/s1-claude/src/launch.rs:117` (s1code direct launch).
  Wire format verified in the installer SDK bundle: initial argv includes `--effort=<value>`, `--thinking=adaptive` or `--thinking=disabled`, `--thinking-display=<value>`, `--model=<ID>`, `--permission-mode=<value>`, and `--settings` where needed. At runtime, the SDK sends stream-json control requests with subtype `apply_flag_settings` carrying `effortLevel` / `fastMode`, plus `set_model` and `set_permission_mode`. Evidence: `apps/server/dist/sdk-DZX4LfOe.mjs:45083, 45131, 46157, 46218, 46232`.

- **Codex.** Launch vector is `<binary> app-server -c thread_unload_delay_secs=0 …`, with additional args tokenized into argv; non-empty `T3CODE_CODEX_LAUNCH_ARGS` overrides instance text. T3 omits the built-in unload-delay override under strict config when version is unknown or below 0.154.0. Effective instance env provides `CODEX_HOME`. After startup, T3 sends `initialize`, binds native sessions via `thread/start` or `thread/resume`, and sends selected `model`, `effort`, `serviceTier`, `approvalPolicy`, `approvalsReviewer`, and `sandboxPolicy` on `turn/start`. Probing uses `account/read` and `model/list` for account and capability data. Today s1code shares one `app-server` across threads; supporting multiple Codex instances requires isolating process pools per effective instance config while preserving native thread ID ownership. See `apps/server/src/provider/codexLaunchArgs.ts:6`, `CodexAdapterV2.ts:1035, 2077`, `crates/s1-codex/src/rpc.rs:96, 369`, `crates/s1-codex/src/wire.rs:147`.
- **Default model and per-turn options.** Project or environment settings initialize new threads; existing threads keep their own selection. Model capabilities govern visibility of `effort`, `thinking`, and `Service Tier`. Model selection flows through the SDK for Claude and JSON-RPC fields for Codex. Instance home controls the provider's own config defaults independently from T3's new-thread defaults.
- **Other providers verified by name in installer bundle.** Antigravity, Cursor, OpenCode, Kiro, Muse Code, Pi, Grok, fx, ACP Registry (specific entries loaded from the registry). Name evidence comes from driver metadata in `utils-BRWZdN09.js:1`, `_chat.settings.providers-CEsjrXd8.js:1`, and other provider UI chunks. s1code stays focused on Claude and Codex.

| T3 RuntimeMode | Claude SDK Permission Path | Codex `turn/start` |
|---|---|---|
| approval-required | default | untrusted / user / readOnly |
| auto-accept-edits | acceptEdits | on-request / user / workspaceWrite |
| auto | auto | on-request / auto_review / workspaceWrite |
| full-access | bypassPermissions (with matching SDK authorization flag enabled) | granular (preserving MCP elicitation) / user / dangerFullAccess |

Permission table derived from `ClaudeAdapterV2.ts:3872, 3908` and `CodexAdapterV2.ts:868`. See [ARCHITECTURE.md §9.1](../ARCHITECTURE.md#91-integration-and-registry) for s1code's current three tiers. When adding defaults, distinguish new-thread initialization, live switching on open threads, and native session resume.

### Commit Messages and PR Templates

`sourceControlWritingStyle.mode` accepts `repo_conventions` (default), `conventional_commits`, and `custom`; `customInstructions` defaults to empty and `followChangeRequestTemplates` defaults to `true`, all overridable per project. Legacy plain strings decode as custom instructions (`S:1098–1134`). These fields shape prompts for generated drafts while repository templates and actual commit/PR operations continue as normal.

## Keybindings

Settings → Keybindings supports searching, recording, unbinding, resetting to defaults, and opening the environment's `keybindings.json`. Format is an ordered JSON array of entries like `{ "key": "mod+j", "command": "terminal.toggle", "when": "terminalOpen && !terminalFocus" }` (`when` is optional). Conditions support `!`, `&&`, `||`, and parentheses. For identical keys, the last matching rule wins. Default rules can be merged in across upgrades without overwriting user customizations. `mod` is Cmd on macOS and Ctrl on Windows/Linux. Edits can live in a client-local file if needed; daemon validation, writes, and change notifications are only required if sharing environment rules across clients. Sources: `packages/shared/src/keybindings.ts:58`, `packages/contracts/src/keybindings.ts:1`, `apps/server/src/keybindings.ts:1`, `docs/user/keybindings.md:48`.

| Category | Default Bindings Summary |
|---|---|
| Workspace | `mod+b` sidebar, `F6` / `Shift+F6` (plus `mod` variants) move focus, `mod+[` / `mod+]` navigate, `mod+alt+b` right panel, `mod+alt+e` maximize, `mod+shift+b` threads panel |
| Terminal | `mod+j` toggle; while terminal focused: `mod+n` new, `mod+w` close, `mod+d` / `mod+shift+d` split; `cmd+shift+[` / `]` switch on macOS, `ctrl+alt+[` / `]` on non-macOS |
| Right panel & diff | `mod+t` new tab (when right panel open), `mod+w` close, `mod+shift+t` reopen, `mod+d` toggle diff (outside terminal) |
| Command & search | `mod+k` command palette, `mod+p` file picker, `mod+shift+f` project search, `mod+f` chat search (outside terminal/preview), `mod+o` open in preferred editor |
| Composer & new thread | `mod+n` / `mod+shift+o` new, `mod+shift+n` new local, `mod+alt+n` new without project; `mod+Enter` opposite of queue/steer while running or background-send draft; `mod+alt+Enter` background-send or send-and-new, `mod+shift+Enter` send queue head, `alt+↑` edit queue |
| Pickers | `mod+shift+m` model, `+h` environment, `+e` effort, `+a` permissions, `+x` workspace, `+g` Git branch, `+l` previous worktree; inside model picker `mod+shift+↑/↓` switches provider |
| Threads | `mod+shift+[` / `]` prev/next, `mod+shift+c` copy reference, `mod+shift+k` copy PR number, `mod+shift+s` settle, `mod+shift+p` pin, `mod+z` undo; desktop `mod+1–9` jumps threads or models depending on context |
| Usage | `mod+u` open; on usage page `c` / `t` / `l` switch view, `mod+shift+1–4` switch period |
| Out of scope for s1code | Preview `mod+shift+j`, focused `mod+r / l / f / = / + / - / 0`; themes `mod+alt+a`, `mod+alt+shift+a / t`; voice `mod+shift+d` |

## Categories Excluded from s1code

- **Themes / Appearance theming.** Color palettes, theme import and community themes, glass opacity, font themes, appearance-linked tweaks, panel animations.
- **Sidebar miscellaneous features.** Project grouping and ordering, Working section, row layouts, multiline rows, sidebar auto-settle, unpin confirmation.
- **SnapShots.** SnapShots, global capture shortcut, reading accessibility text, capture flash, sound, and animations.
- **Voice.** Microphone, dictation shortcut, local and cloud transcription, model/hardware/language, dictionary, noise reduction, and cleanup.
- **Devices.** Device sources, simulators, EAS, Simlock, agent device access.
- **Browser.** Browser profiles, recording, link targets, search engine, agent browser access.
- **Preview windows.** HTML preview width, floating preview, default viewport/zoom/appearance, preview tunnel, and browser preview shortcuts.

## Existing Protocol Skeleton in Current s1code Branch

`crates/s1-protocol/src/settings.rs:11` already defines agent and permission defaults, falling back to `approval-required` when unset. Line 20 of the same file declares instance `enabled`, `binary_path`, `home_dir`, `env`, `custom_models`, `hidden_models`, `default_model`, `default_effort`, and `service_tier`. `crates/s1-protocol/src/ops.rs:242` declares `settings.get` and `settings.update`, and `crates/s1-protocol/src/event.rs:214` declares `SettingsChanged`. Searching the current checkout finds only these protocol declarations—no daemon handlers or storage yet. `crates/s1-provider/src/driver.rs:101` already has a session options carrier, while Codex wire still derives fixed effort from the model. Implementation should wire these structures first and fill missing fields; live updates also require precedence and compatibility rules with `agents.toml`.

## Adoptable Behaviors and Backend Priorities

- **Git writing.** Model commit/PR writing prompts, dedicated model, repo templates, and PR review copy as inheritable settings, paired with a text-generation API returning drafts.
- **Worktrees.** Resolve branch naming, worktree root, remote base, and submodules before creation; combine thread state and local-change protection during cleanup.
- **Git background actions.** Keep fetch and pull policies separate to avoid background pulls colliding with user operations or agent work.
- **Notifications.** Drive client system notifications, sound, and in-app alerts from existing thread events.
- **Send shortcut and mid-turn follow-ups.** Handle send shortcuts client-side; let the daemon decide queue vs. steer based on provider capabilities.
- **Timestamps, confirmations, and diffs.** These preferences mainly affect rendering and action triggers; reuse existing events and data.
- **Backend first.** Deliver scoped settings read/write + change events, instance config/probe consistency, and model capability + parameter pass-through first; then add project Git/worktree defaults, standalone text generation, and background jobs. Multiple Codex instances need session and process isolation, and config writes must be atomic while preserving legacy migration.

## Static Settings Search Index Comparison

The table below records static search entries from both artifacts to locate sections, visible settings, or actions. IDs are UI search anchors. The core table above lists tracked persisted keys and protocols. Dynamic keybinding commands, drivers, and host forms in the index are not expanded. Line numbers refer to registration lines in `apps/web/src/components/settings/settingsSearch.ts`; installer evidence is `settingsSearch-x0nNMZmd.js:1`. Visible control differences for open-source-only search entries still need further verification. For entries not individually verified above, control defaults, server consumption, and s1code mappings remain documented via this index without inferring from IDs.

| Page | Search ID | Label | Open-Source Line | Installer Index |
|---|---|---|---|---|
| general | `project-grouping` | Project grouping | 487 | Yes |
| general | `project-order` | Project order | 493 | Yes |
| general | `working-shelf` | Working section | 519 | Yes |
| general | `thread-notifications` | Thread notifications | 778 | Yes |
| general | `in-app-notifications` | In-app notifications | 784 | Yes |
| general | `language` | Language | 790 | Yes |
| general | `time-format` | Time format | 800 | Yes |
| general | `unpin-confirmation` | Unpin confirmation | 946 | Yes |
| general | `archive-confirmation` | Archive confirmation | 952 | Yes |
| general | `delete-confirmation` | Delete confirmation | 958 | Yes |
| general | `terminal-close-confirmation` | Terminal close confirmation | 964 | Yes |
| general | `quit-confirmation` | Quit shortcut | 970 | Yes |
| appearance | `color-scheme` | Color scheme | 347 | Yes |
| appearance | `theme` | Themes | 354 | Yes |
| appearance | `setting-appearance-contrast` | Contrast | 362 | Yes |
| appearance | `setting-glass-opacity` | Glass opacity | 369 | Yes |
| appearance | `chat-width` | Chat width | 383 | Yes |
| appearance | `html-preview-width` | HTML preview width | 389 | Yes |
| appearance | `thread-details-items` | Thread details | 395 | Yes |
| appearance | `sidebar-row-layout` | Sidebar thread rows | 405 | No matching ID |
| appearance | `effort-display` | Effort display | 415 | Yes |
| appearance | `math-rendering` | Render math | 421 | Yes |
| appearance | `panel-animations` | Panel animations | 427 | Yes |
| appearance | `environment-identification` | Environment identification | 432 | Yes |
| appearance | `interface-font` | Interface font | 439 | Yes |
| appearance | `prompt-font` | Prompt font | 445 | Yes |
| appearance | `code-font` | Code font | 451 | Yes |
| appearance | `terminal-font` | Terminal font | 457 | Yes |
| appearance | `separate-fonts` | Separate fonts | 463 | Yes |
| appearance | `font-smoothing` | Font smoothing | 469 | Yes |
| appearance | `word-wrap` | Word wrap | 476 | Yes |
| appearance | `composer-context` | Composer context | 482 | Yes |
| chat | `tool-call-visibility` | Tool calls in chat | 540 | Yes |
| chat | `screen-reader-announcements` | Screen reader announcements | 550 | Yes |
| chat | `screen-reader-window-title` | Screen reader window title | 560 | Yes |
| chat | `skills-in-slash-menu` | Show skills in slash menu | 839 | Yes |
| chat | `composer-rich-text` | Rich text composer | 845 | Yes |
| chat | `send-shortcut` | Send shortcut | 851 | Yes |
| chat | `follow-up-behavior` | Follow-up behavior | 857 | Yes |
| chat | `side-thread-open-target` | Open subagents and side chats in | 863 | Yes |
| diffs | `diff-color-scheme` | Diff colors | 375 | Yes |
| diffs | `hide-whitespace-changes` | Hide whitespace changes | 813 | Yes |
| diffs | `default-diff-file-state` | Default diff file state | 819 | Yes |
| diffs | `diff-layout` | Diff layout | 825 | Yes |
| diffs | `proactive-panels` | Open pull requests and changes panels proactively | 831 | Yes |
| diffs | `pull-request-links-open-in-app` | Open pull requests in T3 Code | 1258 | Yes |
| keybindings | `keybindings` | Keybindings | 1067 | Yes |
| voice | `voice-transcription-destination` | Transcribe with | 624 | Yes |
| voice | `voice-microphone` | Microphone | 634 | Yes |
| voice | `dictation-shortcut-mode` | Dictation shortcut | 640 | Yes |
| voice | `speech-language` | Transcription language | 646 | Yes |
| voice | `speech-dictionary` | Dictionary | 652 | Yes |
| voice | `speech-project-dictionary` | Project dictionary | 661 | Yes |
| voice | `speech-post-processing-model` | Cleanup model | 670 | Yes |
| voice | `speech-correction-word` | Correction cue | 677 | Yes |
| voice | `speech-silence-filtering` | Silence filtering | 683 | Yes |
| voice | `remove-filler-words` | Remove filler words | 689 | Yes |
| voice | `speech-post-processing` | Clean up transcripts | 695 | Yes |
| voice | `speech-models` | Transcription models | 701 | Yes |
| voice | `speech-hardware` | Transcription hardware and model unloading | 711 | Yes |
| voice | `speech-streaming` | Streaming transcription | 717 | Yes |
| voice | `microphone-test` | Test microphone | 725 | Yes |
| voice | `transcription-test` | Test model | 731 | Yes |
| snap-shot | `snap-shot-enabled` | SnapShots | 1074 | Yes |
| snap-shot | `snap-shot-accessibility` | Include app text | 1080 | Yes |
| snap-shot | `snap-shot-shortcut` | Capture shortcut | 1089 | Yes |
| snap-shot | `snap-shot-sound` | Capture sound | 1095 | Yes |
| snap-shot | `snap-shot-flash` | Capture flash | 1101 | Yes |
| snap-shot | `snap-shot-animations` | Capture animations | 1107 | Yes |
| providers | `compact-idle-threads` | Compact idle threads | 745 | Yes |
| providers | `providers` | Providers | 1113 | Yes |
| providers | `usage-providers` | Usage providers | 1124 | Yes |
| providers | `text-generators` | Text generators | 1135 | Yes |
| providers | `provider-health-check-interval` | Health check interval | 1147 | Yes |
| threads | `project-defaults` | Project defaults and overrides | 306 | Yes |
| threads | `default-model` | Default model | 323 | Yes |
| threads | `fallback-model` | Fallback model | 330 | Yes |
| threads | `default-permissions` | Permissions | 338 | Yes |
| threads | `snooze-options` | Snooze options | 499 | Yes |
| threads | `snooze-limited-threads` | Snooze until limits reset | 507 | Yes |
| threads | `auto-resume-limited-threads` | Resume after usage limits | 513 | Yes |
| threads | `auto-settle-inactive-threads` | Auto-settle inactive threads | 737 | Yes |
| threads | `auto-settle-merged-threads` | Auto-settle merged threads | 752 | Yes |
| threads | `keep-threads-with-pull-requests` | Keep threads with a PR | 760 | Yes |
| threads | `days-before-auto-settle` | Days of inactivity before auto-settle | 769 | Yes |
| threads | `response-streaming` | Response streaming | 806 | Yes |
| threads | `new-threads` | New threads | 911 | Yes |
| threads | `add-project-starts-in` | Add project starts in | 932 | Yes |
| threads | `ghq-clone-layout` | Clone into host folders | 939 | Yes |
| threads | `text-generation-model` | Text generation model | 977 | Yes |
| threads | `thread-title-instructions` | Thread title instructions | 984 | Yes |
| browser | `agent-browser-access` | Agent browser access | 1161 | Yes |
| browser | `browser-profiles` | Browser profiles | 1199 | Yes |
| browser | `browser-default-profile` | Default browser profile | 1205 | Yes |
| browser | `browser-default-viewport` | Default browser viewport | 1211 | Yes |
| browser | `browser-default-zoom` | Default browser zoom | 1217 | Yes |
| browser | `browser-default-appearance` | Default browser appearance | 1223 | Yes |
| browser | `browser-recording-frame-rate` | Browser recording frame rate | 1229 | Yes |
| browser | `browser-recording-key-presses` | Show key presses in recordings | 1234 | Yes |
| browser | `browser-recording-mouse-presses` | Show mouse presses in recordings | 1240 | Yes |
| browser | `browser-link-target` | Open links in | 1246 | Yes |
| browser | `browser-search-engine` | Search engine | 1252 | Yes |
| browser | `browser-auto-show-floating-preview` | Auto-show floating preview | 1266 | Yes |
| devices | `device-sources` | Device sources | 1168 | Yes |
| devices | `agent-device-access` | Agents can use devices | 1178 | Yes |
| devices | `device-hub` | Use devices | 1185 | Yes |
| devices | `device-platform-support` | Local simulators | 1192 | Yes |
| scheduled-tasks | `scheduled-tasks` | Scheduled tasks | 1156 | Yes |
| projects | `project-overview` | Project overview | 313 | Yes |
| projects | `project-actions` | Actions | 1387 | Yes |
| projects | `project-repositories` | Repositories | 1394 | Yes |
| source-control | `automatic-pull` | Automatically pull | 1272 | Yes |
| source-control | `remove-agent-credits-on-merge` | Remove agent credits when merging | 1279 | Yes |
| source-control | `pull-request-merge-method` | Default merge method | 1288 | Yes |
| source-control | `issue-trackers` | Issue trackers | 1295 | Yes |
| source-control | `source-control` | Source control | 1302 | Yes |
| source-control | `source-control-writing-style` | Commit and pull request writing | 1331 | Yes |
| source-control | `follow-change-request-templates` | Follow pull request templates | 1342 | Yes |
| source-control | `source-control-writer-model` | Source control writer model | 1351 | Yes |
| source-control | `review-guides` | Review guides (beta) | 1361 | Yes |
| source-control | `review-guide-model` | Review guide model | 1368 | Yes |
| source-control | `review-guide-instructions` | Review guide instructions | 1378 | Yes |
| worktrees | `storage-worktree-keep-when` | Keep worktrees with local changes | 257 | Yes |
| worktrees | `storage-worktrees` | Worktree cleanup | 276 | Yes |
| worktrees | `storage-worktrees-location` | Worktree location | 288 | Yes |
| worktrees | `worktree-submodules` | Submodules | 918 | Yes |
| worktrees | `start-from-origin` | Start from remote | 925 | Yes |
| worktrees | `worktree-branch-naming` | Worktree branch naming | 1322 | Yes |
| connections | `local-environment` | Local environment | 1407 | Yes |
| connections | `linked-environments` | Linked environments | 1512 | Yes |
| connections | `remote-environments` | Environments | 1520 | Yes |
| connections | `load-balancing` | Load balancing | 1526 | Yes |
| connections | `pull-request-routing` | Pull request sharing | 1536 | Yes |
| access | `environment-icon` | Environment icon | 1400 | Yes |
| access | `network-access` | Network access | 1414 | Yes |
| access | `tailscale-https` | Tailscale HTTPS | 1422 | Yes |
| access | `wsl-backend` | WSL backend | 1431 | Yes |
| access | `t3-connect` | T3 Connect | 1445 | Yes |
| access | `mcp-url` | MCP URL | 1455 | No matching ID |
| access | `connect-device-approval` | Require approval for new devices | 1463 | Yes |
| access | `hold-webhooks-while-offline` | Hold webhooks while offline | 1474 | Yes |
| access | `publish-agent-activity` | Publish agent activity | 1484 | Yes |
| access | `preview-tunnel` | Preview tunnel | 1493 | Yes |
| access | `connections-environment` | This machine | 1502 | Yes |
| secrets | `secret-providers` | Secret providers | 1544 | Yes |
| secrets | `secret-providers-add` | Add secret provider | 1551 | Yes |
| maintenance | `storage-delete-now` | Delete now | 269 | Yes |
| maintenance | `storage-artifacts` | Artifacts and logs | 295 | Yes |
| maintenance | `provider-update-checks` | Provider update checks | 873 | Yes |
| maintenance | `continue-threads-after-server-update` | Continue threads after restarts | 882 | Yes |
| maintenance | `keep-awake-while-agents-work` | Keep awake while agents work | 893 | Yes |
| maintenance | `background-activity` | Background activity | 900 | Yes |
| maintenance | `diagnostics` | Diagnostics | 1038 | Yes |
| maintenance | `git-fetch-interval` | Git fetch interval | 1311 | Yes |
| diagnostics | `telemetry-export` | OpenTelemetry export | 1030 | Yes |
| labs | `boring-sidebar` | Boring sidebar (group by project) | 525 | Yes |
| labs | `boring-sidebar-multiline` | Two-line folder rows | 531 | Yes |
| labs | `guest-links` | Guest links | 570 | Yes |
| labs | `linked-environments-beta` | Linked environments | 577 | Yes |
| labs | `workflows-beta` | Workflows | 584 | Yes |
| labs | `workflow-skipped-runs` | Skipped runs kept | 591 | Yes |
| labs | `prompt-suggestions-beta` | Suggest next prompt | 600 | Yes |
| labs | `simlock-hosts` | Simlock device hosts (alpha) | 607 | Yes |
| labs | `worktree-fast-checkout` | Fast worktree checkout | 616 | Yes |
| labs | `agent-feedback` | Agent feedback | 1051 | Yes |
| about | `app-version` | Version | 991 | Yes |
| about | `update-track` | Update track | 997 | Yes |
| about | `cli-command` | t3 command | 1004 | Yes |
| about | `mobile-app` | Mobile app | 1011 | Yes |
| about | `welcome-page` | Welcome page | 1017 | Yes |
| about | `privacy-policy` | Privacy policy | 1024 | Yes |
| about | `open-source-licenses` | Open source licenses | 1061 | Yes |
| archived | `archive` | Archived threads | 1559 | Yes |

## Schema Field Index

Supplemental audit reference beyond the core table and search index above. Preserves types and default expressions line by line from the open-source config schema, including compatibility, derived, and config-file-only fields. Type references keep their source names, and constants in expressions resolve within the same file or its imports. This appendix is grouped by storage layer and counted separately from UI items above.

### ClientSettingsSchema (Client)

| Field | Type & Default Expression | `settings.ts` Line |
|---|---|---|
| `notificationMode` | `NotificationMode.pipe( Schema.withDecodingDefault(Effect.succeed("off" as const)), )` | 425 |
| `inAppNotificationsEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 428 |
| `diffColorScheme` | `DiffColorScheme.pipe( Schema.withDecodingDefault(Effect.succeed("red-green" as const)), )` | 429 |
| `chatWidth` | `ChatWidth.pipe(Schema.withDecodingDefault(Effect.succeed("comfortable" as const)))` | 432 |
| `htmlPreviewWidth` | `HtmlPreviewWidth.pipe( Schema.withDecodingDefault(Effect.succeed("chat" as const)), )` | 433 |
| `effortDisplay` | `EffortDisplay.pipe(Schema.withDecodingDefault(Effect.succeed("label" as const)))` | 436 |
| `loadBalancingEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 437 |
| `loadBalancingWeights` | `LoadBalancingWeights.pipe(Schema.withDecodingDefault(Effect.succeed({})))` | 438 |
| `appearanceContrast` | `AppearanceContrast.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_APPEARANCE_CONTRAST)), )` | 439 |
| `panelAnimationDurationMs` | `PanelAnimationDurationMs.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_PANEL_ANIMATION_DURATION_MS)), )` | 443 |
| `browserDefaultViewport` | `PreviewViewportSetting.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_BROWSER_VIEWPORT)), )` | 446 |
| `browserDefaultZoomFactor` | `PreviewZoomFactor.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_PREVIEW_ZOOM_FACTOR)), )` | 449 |
| `browserDefaultAppearance` | `PreviewAppearancePreference.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_PREVIEW_APPEARANCE)), )` | 452 |
| `browserRecordingFrameRate` | `BrowserRecordingFrameRate.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_BROWSER_RECORDING_FRAME_RATE)), )` | 455 |
| `browserRecordingShowKeyPresses` | `Schema.Boolean.pipe( Schema.withDecodingDefault(Effect.succeed(false)), )` | 458 |
| `browserRecordingShowMousePresses` | `Schema.Boolean.pipe( Schema.withDecodingDefault(Effect.succeed(false)), )` | 461 |
| `browserLinkTarget` | `BrowserLinkTarget.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_BROWSER_LINK_TARGET)), )` | 465 |
| `browserSearchEngine` | `BrowserSearchEngine.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_BROWSER_SEARCH_ENGINE)), )` | 469 |
| `browserCustomSearchUrl` | `BrowserCustomSearchUrl.pipe( Schema.withDecodingDefault(Effect.succeed("")), )` | 474 |
| `browserAutoShowFloatingPreview` | `Schema.Boolean.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_BROWSER_AUTO_SHOW_FLOATING_PREVIEW)), )` | 478 |
| `browserProfiles` | `Schema.Array(BrowserProfile).pipe( Schema.withDecodingDefault(Effect.succeed([])), )` | 482 |
| `browserDefaultProfileId` | `BrowserProfileId.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_BROWSER_PROFILE_ID)), )` | 486 |
| `confirmQuit` | `QuitConfirmationModeSetting.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_QUIT_CONFIRMATION_MODE)), )` | 490 |
| `confirmThreadArchive` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 493 |
| `confirmTerminalClose` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 494 |
| `confirmThreadDelete` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 495 |
| `confirmThreadUnpin` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 496 |
| `diffFilesCollapsed` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 497 |
| `diffIgnoreWhitespace` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 498 |
| `diffLayout` | `DiffLayout.pipe(Schema.withDecodingDefault(Effect.succeed(DEFAULT_DIFF_LAYOUT)))` | 499 |
| `environmentIdentificationMode` | `EnvironmentIdentificationMode.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_ENVIRONMENT_IDENTIFICATION_MODE)), )` | 500 |
| `glassOpacity` | `GlassOpacity.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_GLASS_OPACITY)), )` | 503 |
| `fontSizeInterface` | `InterfaceFontSize.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_INTERFACE_FONT_SIZE)), )` | 506 |
| `fontSizePrompt` | `PromptFontSize.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_PROMPT_FONT_SIZE)), )` | 509 |
| `fontSizeCode` | `CodeFontSize.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_CODE_FONT_SIZE)), )` | 512 |
| `fontSizeTerminal` | `TerminalFontSize.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_TERMINAL_FONT_SIZE)), )` | 515 |
| `fontFamilyCode` | `FontFamilyPreference.pipe(Schema.withDecodingDefault(Effect.succeed("")))` | 518 |
| `fontFamilyComposer` | `FontFamilyPreference.pipe(Schema.withDecodingDefault(Effect.succeed("")))` | 519 |
| `fontFamilySans` | `FontFamilyPreference.pipe(Schema.withDecodingDefault(Effect.succeed("")))` | 520 |
| `fontFamilyTerminal` | `FontFamilyPreference.pipe(Schema.withDecodingDefault(Effect.succeed("")))` | 521 |
| `fontSmoothing` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 523 |
| `onboardingCompletedAt` | `Schema.NullOr(Schema.String).pipe( Schema.withDecodingDefault(Effect.succeed(null)), )` | 525 |
| `persistComposerContextStrip` | `Schema.Boolean.pipe( Schema.withDecodingDefault(Effect.succeed(false)), )` | 528 |
| `favorites` | `ModelFavorites.pipe(Schema.withDecodingDefault(Effect.succeed([])))` | 532 |
| `providerModelPreferences` | `ProviderModelPreferences.pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 533 |
| `pullRequestMergeMethodOverrides` | `Schema.Record( TrimmedNonEmptyString, PullRequestMergeMethod, ).pipe(Schema.withDecodingDefault(Effect.succeed({})))` | 536 |
| `pullRequestLinksOpenInApp` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 541 |
| `composerRichTextEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 543 |
| `sendShortcut` | `Schema.Literals(["enter", "mod-enter-multiline", "mod-enter"]).pipe( Schema.withDecodingDefault(Effect.succeed("enter")), )` | 544 |
| `followUpBehavior` | `Schema.Literals(["queue", "steer"]).pipe( Schema.withDecodingDefault(Effect.succeed("steer")), )` | 547 |
| `sideThreadOpenTarget` | `SideThreadOpenTarget.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_SIDE_THREAD_OPEN_TARGET)), )` | 550 |
| `proactivePanelsEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 553 |
| `showSkillsInSlashMenu` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 554 |
| `boringSidebarEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 555 |
| `boringSidebarMultilineRows` | `Schema.Boolean.pipe( Schema.withDecodingDefault(Effect.succeed(false)), )` | 556 |
| `toolCallVisibility` | `ToolCallVisibility.pipe( Schema.withDecodingDefault(Effect.succeed("showAll" as const)), )` | 559 |
| `screenReaderAnnouncements` | `ScreenReaderAnnouncements.pipe( Schema.withDecodingDefault(Effect.succeed("status" as const)), )` | 562 |
| `screenReaderWindowTitle` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 565 |
| `threadDetailsUsageEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 567 |
| `threadDetailsItems` | `Schema.Record(Schema.String, Schema.Boolean).pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 570 |
| `threadDetailsOrder` | `Schema.Array(Schema.String).pipe( Schema.withDecodingDefault(Effect.succeed([])), )` | 575 |
| `sidebarRowLayout` | `Schema.Record(Schema.String, Schema.Array(Schema.String)).pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 580 |
| `sidebarWorkingShelfEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 583 |
| `sidebarProjectGroupingMode` | `SidebarProjectGroupingMode.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_SIDEBAR_PROJECT_GROUPING_MODE)), )` | 584 |
| `sidebarProjectGroupingOverrides` | `Schema.Record( TrimmedNonEmptyString, SidebarProjectGroupingMode, ).pipe(Schema.withDecodingDefault(Effect.succeed({})))` | 587 |
| `sidebarProjectSortOrder` | `SidebarProjectSortOrder.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_SIDEBAR_PROJECT_SORT_ORDER)), )` | 591 |
| `sidebarThreadSortOrder` | `SidebarThreadSortOrder.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_SIDEBAR_THREAD_SORT_ORDER)), )` | 594 |
| `timestampFormat` | `TimestampFormat.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_TIMESTAMP_FORMAT)), )` | 597 |
| `voiceMicrophone` | `Schema.String.pipe(Schema.withDecodingDefault(Effect.succeed("")))` | 601 |
| `voiceMicrophones` | `Schema.Array(VoiceMicrophoneEntry).pipe( Schema.withDecodingDefault(Effect.succeed([])), )` | 603 |
| `voiceShortcutMode` | `VoiceShortcutMode.pipe(Schema.withDecodingDefault(Effect.succeed("auto")))` | 606 |
| `speechLanguage` | `SpeechLanguage.pipe(Schema.withDecodingDefault(Effect.succeed("auto")))` | 607 |
| `speechTranslateToEnglish` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 608 |
| `speechCustomWords` | `SpeechCustomWords.pipe(Schema.withDecodingDefault(Effect.succeed([])))` | 609 |
| `speechSilenceFiltering` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 610 |
| `speechStreaming` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 611 |
| `speechRemoveFillerWords` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 612 |
| `speechPostProcessingPrompt` | `SpeechPostProcessingPromptSettings.pipe( Schema.withDecodingDefault( Effect.succeed({ mode: "default" as const, customInstructions: "" }), ), )` | 613 |
| `speechCorrectionWord` | `SpeechCorrectionCue.pipe(Schema.withDecodingDefault(Effect.succeed("")))` | 618 |
| `language` | `Schema.String.pipe(Schema.withDecodingDefault(Effect.succeed("en")))` | 620 |
| `snapShotEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 621 |
| `snapShotIncludeAccessibility` | `Schema.Boolean.pipe( Schema.withDecodingDefault(Effect.succeed(true)), )` | 622 |
| `snapShotShortcut` | `SnapShotShortcut.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_SNAP_SHOT_SHORTCUT)), )` | 625 |
| `snapShotPlaySound` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 628 |
| `snapShotSound` | `SnapShotSound.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_SNAP_SHOT_SOUND)), )` | 629 |
| `snapShotFlash` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 632 |
| `snapShotAnimations` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 633 |
| `wordWrap` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 634 |
| `mathRenderingEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 637 |

### ServerSettings (Server)

| Field | Type & Default Expression | `settings.ts` Line |
|---|---|---|
| `favorites` | `Schema.NullOr(ModelFavorites).pipe(Schema.withDecodingDefault(Effect.succeed(null)))` | 1435 |
| `providerModelPreferences` | `Schema.NullOr(ProviderModelPreferences).pipe( Schema.withDecodingDefault(Effect.succeed(null)), )` | 1436 |
| `worktreeCleanup` | `WorktreeCleanup.pipe(Schema.withDecodingDefault(Effect.succeed(null)))` | 1439 |
| `storageCleanup` | `StorageCleanupSettings.pipe( Schema.withDecodingDefault(Effect.succeed(Schema.decodeSync(StorageCleanupSettings)({}))), )` | 1440 |
| `worktreesDirectory` | `TrimmedString.pipe(Schema.withDecodingDefault(Effect.succeed("")))` | 1444 |
| `fastWorktreeCheckout` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1446 |
| `previousWorktreesDirectories` | `Schema.Array(TrimmedString).pipe( Schema.withDecodingDefault(Effect.succeed([])), )` | 1448 |
| `responseStreamingMode` | `ResponseStreamingMode.pipe( Schema.withDecodingDefault(Effect.succeed("paragraph" as const)), )` | 1451 |
| `agentFeedback` | `Schema.Struct({ mode: AgentFeedbackMode.pipe(Schema.withDecodingDefaultKey(Effect.succeed("off" as const))), }).pipe(Schema.withDecodingDefault(Effect.succeed({ mode: "off" as const })))` | 1454 |
| `enableProviderUpdateChecks` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 1457 |
| `continueThreadsAfterServerUpdate` | `Schema.Boolean.pipe( Schema.withDecodingDefault(Effect.succeed(true)), )` | 1458 |
| `keepAwakeWhileAgentsWork` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 1462 |
| `requireConnectDeviceApproval` | `Schema.Boolean.pipe( Schema.withDecodingDefault(Effect.succeed(false)), )` | 1464 |
| `enableAgentBrowserAccess` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 1468 |
| `enablePreviewTunnel` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 1470 |
| `cloudSpeechCredentials` | `CloudSpeechCredentials.pipe( Schema.withDecodingDefault(Effect.succeed({ openai: "", xai: "", openrouter: "" })), )` | 1471 |
| `speechModelId` | `Schema.String.pipe( Schema.withDecodingDefault(Effect.succeed("handy-computer/parakeet-unified-en-0.6b-gguf")), )` | 1474 |
| `speechAcceleration` | `SpeechAcceleration.pipe(Schema.withDecodingDefault(Effect.succeed("auto")))` | 1477 |
| `speechModelUnloadTimeout` | `SpeechModelUnloadTimeout.pipe( Schema.withDecodingDefault(Effect.succeed("min_15")), )` | 1478 |
| `speechProjectCustomWords` | `SpeechCustomWords.pipe(Schema.withDecodingDefault(Effect.succeed([])))` | 1482 |
| `speechPostProcessingModelSelection` | `Schema.NullOr(ModelSelection).pipe( Schema.withDecodingDefault(Effect.succeed(null)), )` | 1484 |
| `projectAgentBrowserAccessOverrides` | `Schema.Record(ProjectId, Schema.Boolean).pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 1487 |
| `defaultAutoPull` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1490 |
| `defaultProjectScripts` | `Schema.Array(ProjectScript).pipe( Schema.withDecodingDefault(Effect.succeed([])), )` | 1491 |
| `projectScriptOverrides` | `Schema.Record(ProjectId, Schema.NullOr(Schema.Array(ProjectScript))).pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 1494 |
| `projectAutoPullOverrides` | `Schema.Record(ProjectId, Schema.Boolean).pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 1497 |
| `defaultModelSelection` | `Schema.NullOr(ModelSelection).pipe( Schema.withDecodingDefault(Effect.succeed(null)), )` | 1500 |
| `fallbackModelSelection` | `Schema.NullOr(ModelSelection).pipe( Schema.withDecodingDefault(Effect.succeed(null)), )` | 1503 |
| `defaultRuntimeMode` | `RuntimeMode.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_RUNTIME_MODE)), )` | 1506 |
| `projectSettingsOverrides` | `Schema.Record( ProjectId, keepUnknownOverrideKeys(ProjectSettingsOverrides), ).pipe(Schema.withDecodingDefault(Effect.succeed({})))` | 1510 |
| `projectSettingsFolded` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1515 |
| `enableAgentDeviceAccess` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1517 |
| `enableDeviceSupport` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1519 |
| `deviceOnboardingCompleted` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1520 |
| `deviceHosts` | `SshDeviceHostConfigs.pipe(Schema.withDecodingDefault(Effect.succeed([])))` | 1521 |
| `easDeviceHosts` | `EasDeviceHostConfigs.pipe(Schema.withDecodingDefault(Effect.succeed([])))` | 1522 |
| `simlockDeviceHosts` | `SimlockDeviceHostConfigs.pipe(Schema.withDecodingDefault(Effect.succeed([])))` | 1523 |
| `simlockDeviceHostsEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1525 |
| `sidebarAutoSettleAfterDays` | `Schema.NullOr(SidebarAutoSettleAfterDays).pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_SIDEBAR_AUTO_SETTLE_AFTER_DAYS)), )` | 1526 |
| `compactIdleThreads` | `LegacyCompactIdleThreads.pipe( Schema.withDecodingDefault(Effect.succeed(false)), )` | 1529 |
| `idleCompaction` | `Schema.optionalKey(IdleCompactionMode)` | 1532 |
| `snoozeLimitedThreads` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1533 |
| `autoResumeLimitedThreads` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1534 |
| `snoozePresets` | `SnoozePresetSettings.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_SNOOZE_PRESETS)), )` | 1535 |
| `hiddenThreadTags` | `Schema.Array(Schema.Unknown).pipe( Schema.decodeTo( Schema.Array(Schema.String), SchemaTransformation.transform<ReadonlyArray<string>, ReadonlyArray<unknown>>({ decode: (values) => values.filter((value) => typeof value === "string"), encode: (values) => values, }), ), Schema.withDecodingDefault(Effect.succeed([])), )` | 1539 |
| `hideTaggedThreads` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1549 |
| `guestSharingEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1551 |
| `linkedEnvironmentsEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1556 |
| `workflowsEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1558 |
| `workflowSkippedRunsKept` | `WorkflowSkippedRunsKept.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_WORKFLOW_SKIPPED_RUNS_KEPT)), )` | 1560 |
| `promptSuggestionsEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1564 |
| `sidebarAutoSettleKeepPullRequests` | `Schema.Boolean.pipe( Schema.withDecodingDefault(Effect.succeed(false)), )` | 1565 |
| `sidebarAutoSettleOnMerge` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(true)))` | 1568 |
| `backgroundActivity` | `BackgroundActivitySettings` | 1569 |
| `automaticGitFetchInterval` | `Schema.DurationFromMillis.pipe( Schema.withDecodingDefault( Effect.succeed(Duration.toMillis(DEFAULT_AUTOMATIC_GIT_FETCH_INTERVAL)), ), )` | 1571 |
| `providerHealthRefreshInterval` | `Schema.DurationFromMillis.pipe( Schema.withDecodingDefault( Effect.succeed(Duration.toMillis(DEFAULT_PROVIDER_HEALTH_REFRESH_INTERVAL)), ), )` | 1576 |
| `backgroundActivityProfile` | `BackgroundActivityProfile.pipe( Schema.withDecodingDefault(Effect.succeed(DEFAULT_BACKGROUND_ACTIVITY_PROFILE)), )` | 1581 |
| `defaultTheme` | `DefaultThemePreference.pipe(Schema.withDecodingDefault(Effect.succeed("")))` | 1584 |
| `defaultThemeSetAt` | `Schema.String.check(Schema.isMaxLength(64)).pipe( Schema.withDecodingDefault(Effect.succeed("")), )` | 1586 |
| `defaultAppearance` | `DefaultAppearancePreference.pipe( Schema.withDecodingDefault(Effect.succeed("" as const)), )` | 1589 |
| `defaultAppearanceSetAt` | `Schema.String.check(Schema.isMaxLength(64)).pipe( Schema.withDecodingDefault(Effect.succeed("")), )` | 1592 |
| `environmentIcon` | `ForwardCompatibleNullable(EnvironmentMachineKind).pipe( Schema.withDecodingDefault(Effect.succeed(null)), )` | 1595 |
| `defaultThreadEnvMode` | `OmittedWhenNull(ThreadEnvMode)` | 1599 |
| `newWorktreesStartFromOrigin` | `Schema.Boolean.pipe( Schema.withDecodingDefault(Effect.succeed(true)), )` | 1600 |
| `worktreeSubmodules` | `ForwardCompatibleNullable(WorktreeSubmodules).pipe( Schema.withDecodingDefault(Effect.succeed(null)), )` | 1604 |
| `addProjectBaseDirectory` | `TrimmedString.pipe(Schema.withDecodingDefault(Effect.succeed("")))` | 1607 |
| `ghqCloneLayout` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1609 |
| `textGenerationModelSelection` | `ModelSelection.pipe( Schema.withDecodingDefault( Effect.succeed({ instanceId: ProviderInstanceId.make("codex"), model: DEFAULT_TEXT_GENERATION_MODEL, options: [ { id: "reasoningEffort", value: DEFAULT_TEXT_GENERATION_REASONING_EFFORT, }, ], }), ), )` | 1610 |
| `threadTitleInstructions` | `TrimmedString.pipe(Schema.withDecodingDefault(Effect.succeed("")))` | 1624 |
| `branchNamingMode` | `BranchNamingMode.pipe( Schema.withDecodingDefault(Effect.succeed("static" as const)), )` | 1625 |
| `branchNamePrefix` | `TrimmedString.pipe(Schema.withDecodingDefault(Effect.succeed("t3")))` | 1628 |
| `branchNameInstructions` | `TrimmedString.pipe(Schema.withDecodingDefault(Effect.succeed("")))` | 1629 |
| `removeAgentCreditsOnMerge` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1630 |
| `sourceControlWritingStyle` | `SourceControlWritingStyleSetting.pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 1631 |
| `sourceControlWriterModelSelection` | `Schema.NullOr(ModelSelection).pipe( Schema.withDecodingDefault(Effect.succeed(null)), )` | 1634 |
| `reviewGuidesEnabled` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1637 |
| `reviewGuideModelSelection` | `Schema.NullOr(ModelSelection).pipe( Schema.withDecodingDefault(Effect.succeed(null)), )` | 1638 |
| `reviewGuideInstructions` | `TrimmedString.pipe(Schema.withDecodingDefault(Effect.succeed("")))` | 1641 |
| `pullRequestMergeMethod` | `Schema.NullOr(PullRequestMergeMethod).pipe( Schema.withDecodingDefault(Effect.succeed(null)), )` | 1643 |
| `providerInstances` | `Schema.Record(ProviderInstanceId, ProviderInstanceConfig).pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 1648 |
| `observability` | `ObservabilitySettings.pipe(Schema.withDecodingDefault(Effect.succeed({})))` | 1651 |
| `sourceControlHosts` | `Schema.Record(Schema.String, SourceControlHostSettings).pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 1652 |
| `offeredSourceControlProviders` | `Schema.Record(Schema.String, Schema.Boolean).pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 1656 |
| `usageLimitSources` | `Schema.Record(UsageLimitSourceId, UsageLimitSourceConfig).pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 1660 |
| `textGenerators` | `Schema.Record(ProviderInstanceId, TextGeneratorConfig).pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 1663 |
| `secretProviders` | `Schema.Record(SecretProviderId, SecretProviderConfig).pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 1666 |
| `usageHistoryRetentionDays` | `UsageHistoryRetentionDays.pipe( Schema.withDecodingDefault(Effect.succeed(92)), )` | 1670 |
| `usagePriceOverrides` | `Schema.Record(TrimmedNonEmptyString, UsageModelPriceOverride).pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 1674 |
| `usageModelAliases` | `Schema.Record(TrimmedNonEmptyString, TrimmedNonEmptyString).pipe( Schema.withDecodingDefault(Effect.succeed({})), )` | 1678 |
| `usageModelFilter` | `ForwardCompatibleOptional(UsageModelFilter)` | 1683 |
| `mcpServers` | `McpServers.pipe(Schema.withDecodingDefault(Effect.succeed({})))` | 1685 |
| `disabledSkills` | `DisabledSkills.pipe(Schema.withDecodingDefault(Effect.succeed([])))` | 1687 |

### ProjectSettingsOverrides (Server Project Overrides)

| Field | Type & Default Expression | `settings.ts` Line |
|---|---|---|
| `worktreeCleanup` | `Schema.optionalKey(WorktreeCleanup)` | 1270 |
| `defaultModelSelection` | `Schema.optionalKey(Schema.NullOr(ModelSelection))` | 1271 |
| `defaultRuntimeMode` | `Schema.optionalKey(RuntimeMode)` | 1272 |
| `defaultThreadEnvMode` | `Schema.optionalKey(ThreadEnvMode)` | 1273 |
| `newWorktreesStartFromOrigin` | `Schema.optionalKey(Schema.Boolean)` | 1274 |
| `worktreeSubmodules` | `ForwardCompatibleOptional(WorktreeSubmodules)` | 1275 |
| `defaultAutoPull` | `Schema.optionalKey(Schema.Boolean)` | 1276 |
| `defaultProjectScripts` | `Schema.optionalKey(Schema.Array(ProjectScript))` | 1277 |
| `enableAgentBrowserAccess` | `Schema.optionalKey(Schema.Boolean)` | 1278 |
| `enableAgentDeviceAccess` | `Schema.optionalKey(Schema.Boolean)` | 1279 |
| `textGenerationModelSelection` | `Schema.optionalKey(ModelSelection)` | 1280 |
| `threadTitleInstructions` | `Schema.optionalKey(TrimmedString)` | 1281 |
| `sourceControlWriterModelSelection` | `Schema.optionalKey(Schema.NullOr(ModelSelection))` | 1282 |
| `reviewGuideModelSelection` | `Schema.optionalKey(Schema.NullOr(ModelSelection))` | 1283 |
| `reviewGuideInstructions` | `Schema.optionalKey(TrimmedString)` | 1284 |
| `sourceControlWritingStyle` | `Schema.optionalKey(SourceControlWritingStyleSetting)` | 1285 |
| `removeAgentCreditsOnMerge` | `Schema.optionalKey(Schema.Boolean)` | 1286 |
| `branchNamingMode` | `Schema.optionalKey(BranchNamingMode)` | 1287 |
| `branchNamePrefix` | `Schema.optionalKey(TrimmedString)` | 1288 |
| `branchNameInstructions` | `Schema.optionalKey(TrimmedString)` | 1289 |
| `pullRequestMergeMethod` | `Schema.optionalKey(Schema.NullOr(PullRequestMergeMethod))` | 1290 |
| `sidebarAutoSettleOnMerge` | `Schema.optionalKey(Schema.Boolean)` | 1291 |
| `sidebarAutoSettleAfterDays` | `Schema.optionalKey(Schema.NullOr(SidebarAutoSettleAfterDays))` | 1292 |
| `sidebarAutoSettleKeepPullRequests` | `Schema.optionalKey(Schema.Boolean)` | 1293 |
| `continueThreadsAfterServerUpdate` | `Schema.optionalKey(Schema.Boolean)` | 1294 |
| `responseStreamingMode` | `Schema.optionalKey(ResponseStreamingMode)` | 1295 |
| `speechProjectCustomWords` | `Schema.optionalKey(SpeechCustomWords)` | 1296 |
| `providerInstances` | `Schema.optionalKey( Schema.Record(ProviderInstanceId, ProjectProviderInstanceOverride), )` | 1297 |
| `mcpServers` | `ForwardCompatibleOptional(McpServerProjectOverrides)` | 1301 |
| `disabledSkills` | `ForwardCompatibleOptional(DisabledSkillsProjectOverride), } satisfies Record<ProjectScopedServerSettingKey \| "providerInstances", unknown>); export type ProjectSettingsOverrides = typeof ProjectSettingsOverrides.Type; export const keepUnknownOverrideKeys = <Entry extends Schema.Struct<Schema.Struct.Fields>>(` | 1302 |
| `entry` | `Entry, ): Schema.Codec< Entry["Type"], Entry["Encoded"], Entry["DecodingServices"], Entry["EncodingServices"] > => Schema.StructWithRest(entry, [Schema.Record(Schema.String, Schema.Unknown)]); export function isNullableProjectSettingsOverride(key: ProjectScopedServerSettingKey): boolean { return NULLABLE_PROJECT_SETTINGS_OVERRIDES.has(key); } const NULLABLE_PROJECT_SETTINGS_OVERRIDES: ReadonlySet<ProjectScopedServerSettingKey> = new Set< { [K in ProjectScopedServerSettingKey]: null extends ProjectSettingsOverrides[K] ? K : never; }[ProjectScopedServerSettingKey] >([ "defaultModelSelection", "sourceControlWriterModelSelection", "reviewGuideModelSelection", "pullRequestMergeMethod", "sidebarAutoSettleAfterDays", ]); export const DATABASE_COMPACTION_RECOMMENDED_BYTES = 1024 ** 3; export const DatabaseStorageStatus = Schema.Struct({` | 1308 |
| `databaseBytes` | `Schema.Number` | 1336 |
| `reclaimableBytes` | `Schema.Number` | 1338 |
| `incrementalVacuumEnabled` | `Schema.Boolean` | 1340 |
| `compactCommand` | `Schema.String` | 1342 |
| `canReclaim` | `Schema.optionalKey(Schema.Boolean)` | 1344 |
| `reclaimFailure` | `Schema.optionalKey(Schema.String)` | 1346 |

### StorageCleanupSettings (Server `storageCleanup`)

| Field | Type & Default Expression | `settings.ts` Line |
|---|---|---|
| `worktreeKeepWhen` | `WorktreeKeepWhen.pipe( Schema.withDecodingDefault(Effect.succeed("uncommitted-changes")), )` | 1396 |
| `worktreeAfterDays` | `StorageRetentionDays.pipe(Schema.withDecodingDefault(Effect.succeed(null)))` | 1399 |
| `worktreeSettledAfterDays` | `SettledWorktreeRetentionDays.pipe( Schema.withDecodingDefault(Effect.succeed(null)), )` | 1400 |
| `worktreeOnMerge` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1403 |
| `worktreeOnDelete` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1404 |
| `worktreeUnchanged` | `Schema.Boolean.pipe(Schema.withDecodingDefault(Effect.succeed(false)))` | 1405 |
| `browserArtifactsAfterDays` | `StorageRetentionDays.pipe( Schema.withDecodingDefault(Effect.succeed(null)), )` | 1406 |
| `logsAfterDays` | `StorageRetentionDays.pipe(Schema.withDecodingDefault(Effect.succeed(null)))` | 1409 |
