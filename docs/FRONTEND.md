# s1code Frontend Page Specification

> Companion to [ARCHITECTURE.md](./ARCHITECTURE.md) §13.
> Interactive prototype: [prototype/index.html](./prototype/index.html) — open directly in a browser, no build required. Default UI language is English, switchable to Chinese.
> Settled implementation stack: TSX views + custom `ui` layer (on top of `nsh/base`) + Rust-side state.
> The visual language draws inspiration from `cursor.com/agents`'s minimalism (audited hands-on, including a live test conversation), while layout and concepts are redesigned for s1code's own model; empirical measurements and screenshots of Cursor's chat UI live in [research/cursor-chat-ui.md](./research/cursor-chat-ui.md).

## 1. Design Principles

1. **Body text is the protagonist; process is a single gray line.** Agent answers use the largest font size and the `prose` ink, the most prominent text on the page yet a step softer than full ink so long answers do not read as heavy black; reading files, searching, editing, and running commands each appear as a compact gray verb and target. A warm four-dot mark identifies live work and a trailing chevron marks expandable details. Every piece of text takes its color from a role (§7), never from a raw value.
2. **Three-level progressive disclosure.** A turn's work collapses into `Worked for 2m 08s`; clicking expands the step list; clicking a step reveals command output or a diff. Default stays at the minimal level.
3. **One ink color only.** Text hierarchy, surfaces, and dividers are all the same ink color at varying opacities (see `app/theme.json`). Hue is reserved for status: needs attention (amber), additions (green), deletions and failures (red). The one other use of hue is provider logos (the agent rail, model rows, the picker trigger, and model mentions), which only identify the provider: brand colors are the `brand-*` tokens, and monochrome marks take the ink color.
4. **Minimal containers.** Only three elements in the entire conversation carry borders: a single step's detail box, the end-of-turn file list, and the approval block.
5. **Keep the area around the composer clean.** Above the composer, only the approval dock appears when an approval is pending, so approvals never scroll away with conversation content; change counts and other triggers live in the top bar instead of floating above the composer.
6. **Details belong in the right workbench.** Full diffs and subtask overviews open on demand in the right panel without crowding the conversation.
7. **English first.** Every layout must hold up in English first, then be checked in Chinese. English copy is generally longer than Chinese, so button widths and single-line text are sized for English.

## 2. Page Inventory

| Page | Entry Point | Contents | Prototype |
| :--- | :--- | :--- | :--- |
| Main shell | Launch | Sidebar + conversation; right workbench opens on demand | All scenes |
| Thread | Click in sidebar | Title, conversation, approval dock, composer, environment status line | `#scene=parent` |
| Child thread | Expanded delegation link, sidebar, workbench | Same as above; first message notes delegation source; agent and permissions are read-only | `#scene=child` |
| New conversation | First sidebar item, hover `+` on workspace row, `⌘N` | Centered composer with workspace & environment picker above and three quick actions below | `#scene=new` |
| First launch | When no workspaces exist | Same view, with quick actions swapped for opening a local workspace (remote pairing planned in ARCHITECTURE §6) | `#scene=empty` |
| Settings | Bottom of sidebar, `⌘,` | Sidebar switches to settings navigation; right side shows settings content. See [SETTINGS.md](./SETTINGS.md) | [prototype/settings.html](./prototype/settings.html) |
| Search | Second sidebar item, `⌘K` | Centered command palette: conversations, workspaces (new conversation inside), actions; type to filter, Enter to execute, Esc to close | — |
| Pair remote environment (prototype / planned) | Quick action, Settings, `s1://` link | Paste link, verify fingerprint, finish (design only; see ARCHITECTURE §6) | `#ov=pair` |
| Workbench | Top-right header (with diff stats), file list | Two tabs: Changes and Subtasks | `#panel=changes` |

Prototype URL hash parameters: `#scene=`, `#lang=en|zh`, `#theme=light|dark`, `#ov=pair|approvals`, `#panel=changes|tasks`, `#open=g1,diff,check` (pre-expand specific steps), `#auto=once|session|denied` (auto-answer the first approval and play the rest), `#offline=1`. Combine with `&`.

## 3. Layout and Breakpoints

Breakpoints compare window width, not device type.

| Tier | Width | Sidebar | Workbench | Overlays |
| :--- | :--- | :--- | :--- | :--- |
| Wide | ≥ 900 | Fixed width | Side-by-side with conversation | Dropdown menus, centered dialogs |
| Compact | 600–899 | Fixed width, narrower than Wide | Overlays conversation | Same as above |
| Narrow | < 600 | Drawer | Overlays conversation | All become bottom sheets |

Exact dimensions live in code: sidebar width in `app/src/features/shell/Shell.tsx`, max conversation column width and per-tier padding in `app/src/ui/layout.ts`. Both conversation and composer are centered; the composer is slightly wider on each side than the prose column so the left edge of `+` aligns with prose left and the right edge of Send aligns with user-bubble right. On narrow screens, every interactive target has at least a 44pt touch area even when the drawn control is smaller.

**Sidebar** has no border, separated from the main pane solely by background tint, mirroring Cursor's Agents window. Its title bar holds the window controls, left to right after the macOS traffic lights: the logo mark, the sidebar toggle (`⌘B`), Back (`⌘[`), and Forward (`⌘]`). Top to bottom below it: New conversation (trailing `⌘N`, highlighted when on the new-conversation page), Search (trailing `⌘K`), Pinned group, Workspaces group, Settings. The UI drops the separate "Projects" and "Approvals list" concepts: projects are called workspaces everywhere, and pending approvals are handled inside their own threads.

- Hovering the "Workspaces" section header reveals a collapse chevron to fold the whole section; the folder-plus button on the right opens a local folder as a workspace.
- Each workspace row shows a folder icon + name (open-folder icon when expanded); on hover the icon swaps to a collapse chevron and a trailing `+` appears (start a new conversation in that workspace); clicking the row toggles collapse. Right-click or hover `⋯` opens the workspace menu (New conversation, Reveal in Finder, Copy path, Rename, Default agent, Workspace settings, Remove).
- Rename never opens a dialog: it turns the name into an inline field with the text selected, wherever it is chosen (the title pill for the open thread, the sidebar row for a row's menu, the settings row for a workspace in Settings). Enter or blur commits, Esc cancels, and empty or unchanged input changes nothing.
- Thread rows left-align with workspace rows: leading status symbol (§6.1), trailing relative time in tabular numerals. Each workspace shows the most recent few threads by default with the rest under "More", while the active thread stays visible; child threads indent one level.
- Hovering a thread row replaces the timestamp with pin and archive buttons, and resting briefly pops a detail card on the right (full title, workspace path, agent, environment). The thread menu (Pin, Rename, Mark read / unread, Copy title, Archive / Unarchive, Delete) is shared by a row's right-click, the row's trailing `⋯` on narrow layouts, and the title pill's right-click.
- Pinned threads move into the top "Pinned" group and no longer appear under their workspace; pinning does not alter `updatedAt`.
- View menu: grouping (Workspace / None), ordering (Updated / Created), items shown per group, status filter, show archived, mark all read. Unread state is client-side only; opening a thread marks it read, and "Mark all read" resets the baseline timestamp.
- All icon buttons have hover tooltips, showing keyboard shortcuts alongside when present.
- Transport mode never appears in the sidebar; it is shown only in the menu on the status line below the composer and in Settings.

**Window controls** follow the sidebar: while it is open they sit in its title bar; when it is collapsed (wide and compact, remembered across launches) they move to the left of the main top bar so the toggle never disappears. On narrow widths the same toggle icon opens the drawer, and the drawer's title bar carries the full controls. Back and Forward walk the main view's history of threads and the new-conversation page: opening a thread from the sidebar, `⌘K`, a delegation link or a notification, and `⌘N`, push an entry; Back and Forward never push, are disabled when there is nowhere to go, and skip threads that were deleted. Settings is not part of the history; its navigation shows only the logo, it has its own Back to app, and `⌘[`, `⌘]` and `⌘B` do nothing while it is open. The Web target has no traffic lights, so the controls start at the left edge.

**Top bar** contains only the title pill (child threads include the parent thread name as a link back), the environment indicator, diff stats (`+N −M`, opening the Changes tab in the workbench), the More menu, and the workbench toggle.

- Double-clicking the title pill renames the thread in place; right-clicking it opens the thread menu.
- The environment indicator sits right of the title: an icon chosen by the thread's own environment kind, the environment name as text on wide widths, and the name in its tooltip. It turns amber while that environment is reconnecting or offline, and opens Settings › Environment.
- On wide and compact widths the More menu holds only Archive / Unarchive and Delete (plus the replay items in scene mode); the rest of the thread menu is on the title's right-click. Narrow widths have no right-click, so the More menu there shows the whole thread menu.

**Input area**, top to bottom: approval dock (only when an approval is pending), composer, environment status line.

- Inside a conversation, the composer is a pill-shaped bar with a hairline border and no shadow: `+` at bottom-left, model picker and Send at bottom-right. It grows up to a few lines before scrolling internally. On the new-conversation page it is a larger rounded box with workspace and run-location pickers on a row above.
- The model picker mirrors T3 Code inside a single popover: a rail of agent logos on the left (locked on existing conversations), a searchable model list in the middle (logo, display name, check, `⌘1–⌘9` in fixed columns), reasoning effort on the right, and the speed segment and permission menu along the bottom. "Agent default" passes no model or effort so the agent's own CLI configuration decides; the picker does not claim what that resolves to, because Claude Code reports its recommended default even when the user's settings pick another model.
- Model and thread mentions render inline in sent messages (logo plus underlined model name; chat icon plus thread title, which opens the thread), with the original token as their copy text; tokens naming an unknown agent or model stay plain text.
- The environment status line shows only `project · location`, tucking the full path into its menu; it sits flush under the composer, aligned horizontally with the composer edges, with the context ring at its right end.
- The context ring reflects the context usage and window reported by the agent at the end of the latest turn, turning yellow then red as it approaches the limit (see `app/src/features/composer/ContextRing.tsx` for thresholds).

**Message minimap**: A short tick on the left of the conversation for each user message, longer and darkest for the active one; the hovered tick grows longer still. Hovering shows a narrow card with one line of the user message and one line of the reply, each truncated, and clicking jumps to it. Scrolling away from the bottom shows a "Scroll to bottom" button. Soft fades at the top and bottom edges of the conversation appear only while content is scrolled beyond that edge.

## 4. Conversation Grammar

### 4.1 Step Lines

Every tool call is a single line: `verb target suffix`. Verbs and suffixes use ink tier 3 and targets tier 2, so a process line always stays lighter than the answer prose. A persistent trailing chevron turns downward when the row opens.

The daemon emits only action codes and structured data (ARCHITECTURE §9.2); the view layer looks up localized verbs from `app/locales/app.yml` by action code and locale. Target is a filename, directory, query, command, URL, or agent name; suffix is line count, match count, line diff (`+6 −4`), duration, or status (non-zero command exits and failures appear in the suffix). Expanding reveals that step's details: file excerpt, match list, line-level diff (full file goes to the workbench), command and output, subtask summary, or structured result. Running commands auto-expand and tail their output. Live plans open their checklist. Either detail can be closed while work continues.

In-progress states switch to progressive participles: `Running`, `Thinking`, `Editing` (zh-CN: `正在运行`, `思考中`, `正在编辑`), with a three-second highlight sweeping across the label. A small cluster of moving dots identifies active work.

Three additional status lines share the same styling: `Waiting for 1 subagent, continues when all finish`, `Received 2 subagent results`, and `Waiting for your approval to run …`.

### 4.2 Summaries

- Each run of steps between prose messages has one disclosure. While work runs, the label follows the latest active target. A pending permission request takes precedence. Opening the disclosure shows the individual actions and their details in order.
- Completed segments count normalized actions in first-seen order. A separate destructive suffix keeps failures visible even when the action text is clipped. The outer elapsed disclosure carries the failure count while collapsed.
- Once a turn with process items finishes, `Worked for 2m 08s` appears above the turn with the process collapsed by default, leaving only the final answer; clicking it expands the step list. Expanding or collapsing any line (`Worked for`, a segment summary, a single step) keeps the clicked line where it is on screen: the rows open below it and push the answer down.
- When files were modified during a turn, a file list appears below the answer (filename, diff counts, and agent name if modified by a subagent); clicking any row opens its diff in the workbench.

Merging and summarizing are pure presentation rules computed by the view layer from adjacent item kinds and do not enter the protocol.

### 4.3 Other Elements

| Element | Presentation |
| :--- | :--- |
| User message | Right-aligned bubble |
| First message from delegation | Same bubble, with a small line above noting who delegated it and from which thread |
| Agent response | Plain body text with no avatar or bubble; trailing caret while streaming |
| Below response | Copy button + timestamp in tier-4 ink |
| New context | Centered hairline + `New context` + handoff note; written when the agent session restarts (switching agents, an orchestration `freshContext` send, a failed resume). The UI has no action of its own to start one |

## 5. Approvals

1. When the active thread or any of its child threads has a pending approval, the approval block docks above the composer in three lines: who wants to do what and from where; the command prefixed with working directory; and three right-aligned actions. In the conversation stream, only a single gray line stays in place.
2. The three actions from left to right: **Deny**, **Allow `cargo test` for session**, **Allow once**. Only **Allow once** is a solid button.
3. The session-allow button states the exact allowed scope (executable name or command prefix) directly on the button without broadening to other commands in the same category. On narrow screens where it does not fit, drop the scope and show `Allow for session`.
4. Delete operations do not offer Allow for session.
5. After answering, the approval block disappears and the space above the composer is clean again; the gray line in the conversation becomes the actual executing step line.
6. Pending approvals in other threads never interrupt the current thread: an amber dot appears at the start of that thread's row in the sidebar, and clicking into it handles the approval. There is no cross-thread approvals list.
7. When an environment disconnects, approval buttons for that environment are disabled and the source label changes to amber `Available after reconnect`.
8. When the window is not frontmost, an OS notification is sent.
9. In a child thread's permission menu, options broader than the parent thread are disabled with an explanation; a child thread's agent cannot be changed mid-session.

## 6. States

### 6.1 Thread

Leading status symbols in the sidebar sit in a fixed-width slot; see `rowState` in `app/src/features/sidebar/view.ts` for the mapping.

| State | Sidebar Leading Indicator | In Conversation | Composer |
| :--- | :--- | :--- | :--- |
| `idle`, read `completed` | Gray dot | — | `Send a follow-up` |
| `running` | Dot matrix pulsing cell by cell | Active step line pulses | Placeholder reflects "Messages while working" (queue or steer); Send turns into Stop |
| `waiting_approval` | Amber dot | Line `Waiting for your approval to run …` | Approval block appears above |
| Unread `completed` | Blue dot | — | — |
| `failed` / `interrupted` | Red dot | Delegation line suffix `not finished` or `stopped` | — |
| Has draft | Hollow circle | — | — |

### 6.2 Connection

| State | Sidebar Subtitle | Status Line Below Composer |
| :--- | :--- | :--- |
| Online | Environment name | Green dot + environment name + working directory + transport and latency |
| Reconnecting | Environment name + `reconnecting` (amber) | Spinner + `Reconnecting to …, will catch up from seq N` |
| Offline | Environment name + `offline`, whole group dimmed | — |

No banners are used. After reconnecting, a brief toast notes how many events were caught up; remote tasks continue unaffected by client disconnects.

## 7. Design Tokens

Ink is the sole base color; all other tiers derive from it via opacity. All tokens live in `app/theme.json`, each with light and dark values (that file is the source of truth). UI code never uses raw color values or palette class names—only tokens.

`theme.json` uses shadcn's `cssVars` format (`theme` / `light` / `dark`), and values must be CSS colors: `ink` is `rgb(28 28 30)`, tiers are `rgb(28 28 30 / 0.74)`, or you can define just `ink` and use opacity modifiers like `text-ink/74`. Built-in shadcn tokens (`foreground`, `muted-foreground`, `muted`, `border`, `primary`, `popover`) also point to the ink scale so `TextView` and `DiffView` defaults match automatically. Naming avoids two collisions: text tiers are named `fg-1…4` (naming them `text-1…4` would generate `text-text-1`), and keyboard focus color is named `focus` (shadcn's `accent` means hover surface, a different semantic).

- **Text tiers**: `fg-1` full ink, `fg-2` secondary, `fg-3` step verbs and section headings, `fg-4` meta and chevrons. Sidebar row text uses tier 2, with only the selected row using tier 1.
- **Conversation text roles**: each kind of text in the conversation has one color, and the role decides it:

  | Role | Token | Light / dark |
  | :--- | :--- | :--- |
  | User message (bubble) | `fg-1` | full ink |
  | Agent answer prose (paragraphs, list items, table cells) | `prose` | ink at 0.88 / 0.90 |
  | Headings, bold, inline code and links inside an answer (links underlined) | `fg-1` | full ink |
  | Code block text | `fg-2` | ink at 0.74 |
  | Blockquote | `fg-3` | ink at 0.62 / 0.60 |
  | Process line verb and suffix / target | `fg-3` / `fg-2` | — |
  | Meta (timestamps under an answer) | `fg-4` | — |

  Claude Code's desktop app, measured on 2026-12-01, draws answer body, headings, bold and the user bubble in one near-black ink (about `rgb(32 32 32)` on white) and secondary text near half ink; s1code keeps one ink but softens only the prose so headings and emphasis still stand out from it. `prose` stays above WCAG AA on both backgrounds (about 11:1 in light).
- **Enforced by `cargo xtask lint-app`** (see DEVELOPMENT §2): raw color literals anywhere under `app/src`, text or icon color classes (`text-`, `tint-`, `caret-`, `placeholder:text-` with a theme color) or a `color` style key in `app/src/features`, the `prose` color outside `app/src/ui/Markdown.tsx`, and different light and dark key sets in `theme.json` all fail. Features pick text color only through `tone` or role props of `app/src/ui` components.
- **Surfaces and lines**: `surface-*` are graduated fills for hover, selection, and active states; `line-*` are dividers and composer/approval strokes—all low-opacity ink.
- **Status colors**: `warning` (approvals, waiting, reconnecting), `success` (`+N`, added lines, online), `destructive` (`−N`, deleted lines, failed), `focus` (unread dot, keyboard focus ring).
- **Interactive states change background only**: Hover, active, selected, and open-menu states swap only `surface-*` fill without changing text or icon color. Process disclosures keep their chevrons visible across hover and keyboard focus.
- **Type scale and radii**: Font-size tiers live in `app/src/ui/Txt.tsx` (chrome, conversation body, process lines, code, etc.; compact tier steps body text down by one), radius tokens are `radius-*` in `theme.json`; buttons are fully rounded pills.
- Primary buttons are solid ink—no brand accent color.

## 8. Component Layer

`nsh/base` provides only behavior; all appearance comes from `app/src/ui/`. See [AGENTS.md](../AGENTS.md) §4 for import boundaries. `features` may use layout classes (`flex`, `gap`, `padding`), while colors, typography, radii, and other visual styling stay inside `ui`.

### 8.1 Shared Components (`src/ui/`)

One file per component or component family; see ARCHITECTURE §13.6 for styling props (`class` and `<part>Class`) and state variants.

- Icons use the custom `Icon` component (monochrome SVGs in `assets/icons/` tinted to match text color); never substitute characters for icons.
- Shortcuts are split into individual keycaps (`Kbd`) with spacing between label text and keycaps inside tooltips.
- Every popup of a menu is either all-icons or no-icons: in an icon menu every row, submenu triggers included, has a leading icon; in a plain menu none does, and `ui/Menu` reserves no leading slot, so every label starts at the same x. Check marks always sit at the trailing edge, never in the leading slot. A submenu is its own popup and follows the rule on its own.

Implementation notes:

- Below 600px window width, `ui/Menu` switches to `Sheet`. NSH's own `Menu` turns into a bottom sheet only on mobile form factors, ignoring window width.
- `ToastStack` must be given an explicit width (`w-full`), otherwise toasts render at width 0.
- Apply `TitleBar` padding to an inner `View`; putting padding on `TitleBar` itself overwrites its traffic-light inset.

### 8.2 Domain Components (`src/features/`)

Domain components are grouped by area under `app/src/features/<area>/`. Every interactive component must visibly render hover, active, keyboard focus, selected, and disabled states.

## 9. 文案与国际化

- 界面里每一段给人读的文字都来自 `t(key)`，包括按钮、占位符、提示、无障碍标签。
- 键名说明用途而不是内容，如 `approval.allowOnce`；一整句放在一个键里，变量用 `%{name}`，不在代码里拼接半句话。
- 带数量的文案拆成 `.one` 与 `.other` 两个键。
- 时长（`2m 08s`、`2 分 08 秒`）与相对时间（`3d`、`3 天`）由 `src/i18n` 的辅助函数生成。
- Thread 标题、文件名、命令、Agent 的回答是内容，不翻译。Agent 名称是专有名词，不翻译。
- 中文用全角标点，中文与英文、数字之间留空格。
- 原型里的消息表与正式工程的 `locales/app.yml` 用同一种占位符与缺键表现，可直接迁移。

## 10. NSH Component Mapping

Component names come from NSH docs and were verified on 0.7.2 in [Spike A](./spikes/spike-a.md). Because the NSH docs site tracks `main` ahead of released versions, always verify against the installed crate before writing code.

| UI Part | NSH Component | Notes |
| :--- | :--- | :--- |
| Conversation + Workbench side-by-side | `ResizablePanelGroup` | Workbench overlays conversation below Compact |
| Narrow drawer, bottom sheet | `Sheet` | — |
| Sidebar list | `List` | Only two indentation levels; `Tree` is unnecessary |
| Conversation | `List` | Variable-height rows, top-aligned with `maintainVisibleContentPosition` so a short thread grows downward and an expanded line can open below itself (a bottom-aligned list has no room to grow down); the view follows the end while pinned there, re-pinning after each rows change because a turn collapsing into `Worked for` is not followed on its own. A toggle turns the end-follow off before the rows change, so the clicked line stays put; it scrolls back to the earlier reading position only when a measurement after layout shows the view moved. On macOS and the Web target `measureScrollPosition()` and `onScroll` do not report a position the platform reached by following the end (they read the start until the user scrolls), so the code never trusts a reading the list itself did not move away from. `onLoadMoreAtStart` loads earlier history (verified prepend without scroll jump); prepended items deduplicate in store |
| Step line | `Text` composition | Plain text |
| Agent body | `TextView` | Markdown; enables `options.streaming` and `streamingCaret` while streaming, styled per part via `classes` |
| Line-level diff | Custom rows (in conversation & workbench) | `DiffView` is a scroll container requiring a fixed height inside list rows, so inline conversation diffs use custom rows. Full-file diffs in the workbench will use `DiffView` (verified `oldValue`, `newValue`, `language`, `layout`, `expandAll`, `fontSize`, `lineHeight`); expanding all 2000 lines causes occasional long frames while scrolling, so collapse by default |
| Command output | Monospace `Text` + `Scroll` | May also evaluate `Terminal` (TBD) |
| Composer | `Input` (`nsh/base`) | IME composition state via `onCompositionChange`; macOS Chinese IME needs manual verification |
| Search palette | `Command` inside `Dialog` | Wrapped in `ui/CommandPalette.tsx`; shortcut `mod+k` bound via `keymap.bind` |
| System notifications | `Notifications` | See `features/shell/notify.ts` |
| Tray | `Tray` | Planned; defer until packaging |

Empirical findings on effects and styling:

- Text fade: `style={{ maskImage: `linear-gradient(to right, ${token("ink")} 70%, transparent)` }}` paired with `line-clamp-1 text-clip` works on macOS and Web; Windows and GPUI do not draw masks, so fall back to `text-ellipsis` there. On Web, English wraps at word boundaries and clips whole words—fall back to ellipsis if that becomes distracting.
- The live trace uses a moving gradient mask on macOS and Web. A static mask cannot animate its stops through NSH motion channels, so the mounted live label updates its mask on animation frames. The dot pattern approximates the four-dot execution variant. Reduced motion keeps the mark still and removes the sweep and label transitions.
- Changes of target crossfade. NSH motion animates opacity and transforms, so the suffix takes its new layout width immediately. Child detail height also changes immediately. Segment summaries can crossfade in place while the segment is mounted. When the visible active turn finishes, its outer elapsed disclosure fades in and moves left into place. Opening history shows settled rows immediately.
- `Text` line clamping uses `line-clamp-*` classes rather than a prop.
- `Menu`'s `backdropClass` takes effect only when presented as a bottom sheet.
- On the Web target, `active:` emits no styles ([Spike A §7](./spikes/spike-a.md)): pressing even clears the hover background, confirmed on `Button` and `ListItem` in the app; native behavior still needs confirmation. Focus rings are confirmed visible on step lines in the app, though missing on Spike A demo buttons for an uninvestigated reason—reconcile after MVP.
- Tailwind does not support `before:` / `after:`; default text color is black in both light and dark modes, so always set it explicitly.

## 11. State Ownership

- **Business state** (environments, projects, threads and their statuses, conversation items, pending approvals): lives entirely in the Rust client core, exposed as read-only accessors through `s1-native`, with `src/store` as a thin wrapper.
- **UI state** (which step is expanded, whether drawer/workbench is open, composer drafts, scroll position, locale and theme choices): stays in the view layer, remembered per thread.

The conversation list changes only when items are added or removed; streaming text and command output update only the individual item's own accessor.

## 12. Development Workflow

- **Default inner loop**: Start with the narrowest check in [DEVELOPMENT.md §2](./DEVELOPMENT.md#2-common-commands)—`./scripts/web.sh` for fixed-scene UI iteration and `cargo xtask test-app app/App.test.tsx` for headless `en` / `zh-CN` verification (see §6.2 and §6.3 for scene values and hot reload).
- **Native macOS check**: Run `./scripts/native.sh <port>` (or `./scripts/shots.sh`) when a change touches macOS window chrome, focus, shortcuts, IME, platform widgets, or live-daemon behavior; pure fixed-scene layout tweaks do not require a native build on every iteration.
- **Broad regression matrix**: For major page or layout changes, verify across 3 width tiers × 2 themes × 2 locales (`cargo xtask test-app app/visual/walk.test.tsx --target macos` or `--target web`) and check affected states against §6.
- **Live screenshot regression**: `./scripts/shots.sh polish` (conversation UI) and `./scripts/shots.sh settings` (settings page); see DEVELOPMENT §6.4.

## 13. Out of Scope

Deferred to Phase 2 and beyond: interactive terminal, project scripts, worktree management UI, QR-code pairing, and file browsing in the workbench.
