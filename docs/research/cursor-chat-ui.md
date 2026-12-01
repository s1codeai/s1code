# Cursor 3.32.24 Agents Window UI Measurements

The local `/Applications/Cursor.app` is version `3.32.24`, and the running window displays `Grok Build Agents`. Screenshots were captured in light mode with a `1280 × 800` window positioned at screen top-left `(320, 140)`. The current display outputs `1920 × 1080 @ 1x`, so `screencapture -R` matches the rectangle dimensions with no `2x` raw screenshots available. All dimensions below are logical `px`. Values marked "approx." were measured from screenshots, and color values were sampled after converting screenshots to `sRGB`. Screenshot coordinates use the window's top-left corner as the origin.

Because the sidebar had no active chats during capture, runtime verification covered the New Chat screen, filter menus, and shortcut tooltips. Existing styles and behaviors were cross-checked by reading `workbench.glass.main.css`, `workbench.glass.main.js`, and `workbench.anysphere-ui.js` under the local `Contents/Resources/app/out/vs/workbench/`. Source branches are noted below to distinguish configured values from runtime measurements. Theme switching, menu selection changes, text input, and message submission were not performed.

## A. Global Typography and Color Scales

| Purpose | Font | Size / Line Height | Weight |
| --- | --- | --- | --- |
| Base UI | `var(--cursor-font-family, var(--vscode-font-family, -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif))` | `13 / 18 px` | `400` |
| New sidebar chat title, group label, menu body | UI | `13 / 18 px` | Regular `400` |
| Secondary readouts | UI | token `12 / 16 px` or `11 / 14 px` | `400` |
| Glass chat body | UI | `15 / 24 px` | Regular `400` |
| Chat tool row, auxiliary copy | UI | `14 / 22 px` tool token, `13 / 18 px` tray token | Regular `400` |
| Inline code | `--cursor-font-family-mono` | `0.9em`, `13.5 px` in default body, inherited line height | Inherited |
| Code block | `--cursor-font-family-mono` | Follows code renderer and editor config | Inherited |

The mono stack is `var(--monaco-monospace-font, ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, 'Liberation Mono', 'Courier New', monospace)`. Inline code background `--markdown-inline-code-bg` falls back to `--cursor-bg-secondary`. Default border radius is `4 px` with padding `1.5px 2px`, overridable by density or renderer branches.

Glass base color scales use `--cursor-base`, with primary, secondary, tertiary, and quaternary at `100% / 74% / 62% / 36%` respectively. Glass strokes for primary, secondary, tertiary, and quaternary are `20% / 12% / 8% / 4%` of the base color. Light-mode screenshot samples are approximately `#FAFAFA` for the main canvas, `#FFFFFF` for the input box and popovers, `#F1F1F1` for the resting input border, and warm neutral `#F1F1EE` to `#F1F1F1` for the sidebar. The sidebar background composites with content behind the window. The bundle also defines dark-mode baselines `--cursor-base: #F5F5F5`, `--cursor-pane: #191919`, and `--cursor-bg-hover: #F5F5F514`; dark mode was not measured in this pass.

## B. Sidebar

![Window controls and sidebar](cursor-shots/01-sidebar.png)

- Measured sidebar width is approx. `260 px`, including an approx. `1 px` divider on the right. The macOS top bar token is `40 px`. Traffic-light diameter is approx. `14 px`, with centers at approx. `(21,20)`, `(44,20)`, and `(67,20)`; the first circle's left edge is at approx. `14 px` and top edge at approx. `13 px`.
- The first item `New Chat` starts at `y≈48`, approx. `8 px` below the chrome bottom edge and approx. `21 px` below the traffic lights' bottom edge. The row is approx. `243 × 30 px`, with approx. `8 px` horizontal sidebar padding, approx. `2 px` inter-row gap, and approx. `8 px` border radius. Left icon and text start at approx. `x=17` and `x=40`. Selected background sampled here is approx. `#E4E1E0`.
- Current top-level group headings are `Projects` and `Repositories`, with label starts at approx. `x=17` and vertical centers at approx. `171 px` and `251 px`. Filter and add-repository button centers are at approx. `x=202` and `235` respectively. The grouping switcher menu also includes `Workspace`. The new sidebar group label token is `13 / 18 px`, horizontal padding `9 / 4 px`, vertical padding `4 px` top and bottom, single-row height `26 px`, and group spacing `16 px`.
- New rows are rendered by `Sidebar.MenuButton` with default min-height `28 px`, border radius `8 px`, row gap `2 px`, vertical padding `5 px` top and bottom, and standard horizontal padding `8 px` left and right. Child rows can add `10 px` indentation. Leading slot is `14 px`, right accessory box is `20 px`, and action icons are `13 px`. Default active and hover states read `--cursor-bg-active` and `--cursor-bg-hover`. Workspace headers use a collapsible group label with `folder` and `folder-open` icons. Idle, hover, and selected backgrounds switch via the same CSS variables without changing row geometry. Because the list was empty, on-screen pixel dimensions for chat and workspace rows were not measured.
- The same CSS also contains legacy `.agent-sidebar-cell` rules. A single row reaches `28 px` from `16 px` line height plus `6 px` top/bottom padding, with `6 px` border radius, `5 / 8 px` horizontal padding, `1 px` grid row gap, `12 / 16 px` title, and `11 / 14 px` caption (such as timestamps). Legacy header top row height is `35 px` and section title height is `24 px`. These dimensions belong to the legacy class.
- New relative timestamps use `tabular-nums` and right alignment in a fixed `26 px` persistent column. Trailing offset to the icon column is adjusted by `(20 - 14) / 2 = 3 px`. Enabling `Show → Updated` displays a persistent readout; some layouts default to showing it inside the hover/focus action area. The trailing area can also host environment and PR icons.
- `More` uses the same row style with `tone: muted`, reserving the leading slot when no icon is present. The source shows a grouped path appending `8` items at a time, displaying the final item directly when only one remains.

## C. Chat Row Status

Standard agent rows use `agent-status-display-icon.react.js`, whose inner dot comes from `AgentStatusDot`. The dot slot is `14 × 14 px`, and the static dot is `6 × 6 px` with full circular radius. Standard project rows have a separate project icon and badge branch.

| Status | Chat Row Rendering | Filter Menu Icon |
| --- | --- | --- |
| Done / Read | Solid gray dot. Fill is `55%` of `--cursor-icon-quaternary` | `check-circle` |
| Unread / Completed Unread | Solid `--cursor-icon-accent-primary` dot. Resting standard row uses `opacity: .88`, restored to `1` on hover or highlight | `bell` |
| Working / Running | `10 × 10 px`, `sine_3x3` dot matrix, `8` frames, `175 ms` per frame, `1.4 s` per cycle. Inherits `currentColor` by default; overridable by project progress color | `loading`, shown as a radial spinner icon in screenshots |
| Needs Attention / Awaiting Approval | Solid yellow dot, `--cursor-icon-yellow-primary`. Pending items and approvals map to the `needs_attention` branch | `exclamation-circle` |
| Error | Solid red dot, `--cursor-icon-red-primary` | `x-circle` |
| Draft | Hollow circle, `1 px solid --cursor-icon-quaternary` | `circle-dashed` |
| Archived | `archive` glyph, `sm` icon size | Standalone `Archived` toggle |

Source precedence is `migrating → archived → draft → in_progress → needs_attention / error / done`. The unread marker can coexist with multiple states; the accent dot on standard rows is derived from `done + hasUnreadMessages`. Running migrations may borrow the Working dot matrix; all other static status dots are unanimated.

## D. Filter and Context Menus

![Filter menu and Status submenu](cursor-shots/03-status.png)

Top-level menu from top to bottom:

1. `Grouping` (current value `Repository`)
2. `Ordering`
3. `Show`
4. Separator, section header `Filters`
5. `Status`
6. `PR`
7. `Environment`
8. `Source`
9. `Archived`
10. Separator, `Mark All as Read`

| Submenu | Order |
| --- | --- |
| Grouping | `Repository` → `Workspace` → `Updated` → `Status` → `Environment` → `Source` |
| Ordering | Under `Chats`: `Updated` → `Status`; under `Groups`: `Updated` → `Manual` |
| Show | `Updated` → `Environment` → `PR` → Separator → `Workspace` → `Branch` → `Machine` |
| Status | `Needs Attention` → `Error` → `Unread` → `Working` → `Draft` → `Done` |
| PR | `PR Draft` → `PR Open` → `PR Merged` → `PR Closed` → `No PR` |
| Environment | `Cloud` → `Local` |
| Source | Locally visible order: `Desktop` → `Mobile` → `Web` → `CLI` → `Grok Bot` → `Setup` → `Slack` → `Linear` → `Source Control` → Separator → `SDK` → `API`. Source code also lists `Automations` → `Bugbot` → `Frontend QA` → `Local`; visible items are filtered by available sources. |

Both the main menu and the Status submenu are approx. `218 px` wide, with menu item height approx. `30 px`, labels `13 / 18 px`, and left icons approx. `14 px`. The popup uses `12 px` border radius, elevated background, and popup shadow. Submenus dock to the right edge aligned with the parent row's top edge, with checkmarks on the right. Measured menu hover background is approx. `#F1F1F1`. See screenshots: [Grouping](cursor-shots/04-grouping.png), [Ordering](cursor-shots/05-ordering.png), [Show](cursor-shots/06-show.png), [PR](cursor-shots/07-pr.png), [Environment](cursor-shots/08-filter-environment.png).

`sidebar-context` ordering in `agent-menu-controller.js` is listed below. Row capabilities, archived state, pinned state, and source determine the active subset; right-click was not simulated on the empty list.

| Group | Source Copy |
| --- | --- |
| Agent | `Pin` / `Unpin` → `Rename` → `Edit Icon` (project) → `Mark as Read` / `Mark as Unread` |
| Organization | `Fork` → `New Agent` (project) → `Move to` → `Add to Project` → `Group` |
| Meta | `Copy` → `Share` → `Invite` (project) → `Open in Web` (Cloud) → `Open in New Window` |
| Lifecycle | `Archive` → `Archive All Below` → `Unarchive` (archived). Drafts use `Discard`; the corresponding branch for shared projects uses `Leave Project`. |

## E. New Chat Screen

![New chat composer](cursor-shots/02-new-chat.png)

- The right-hand main area spans `x≈260–1280`. The form is horizontally centered in the main area at `x≈770`. In an `800 px` tall window, the environment row is centered at approx. `y=331`, the input box spans `x≈466–1074, y≈351–457`, and the chips' bottom edge is at approx. `y=497`. The whole group occupies approx. `y=319–497`, centered at `y≈408`, close to the main area's vertical midline.
- The top row shows `s1code ▾`, `main ▾`, `Cloud ▾`. The first item starts approx. `13 px` right of the box's left edge, at `13 / 18 px`, weight `400`. The [Run on](cursor-shots/09-run-on.png) menu lists `Cloud`, `This Mac`, `This Mac (Self-Hosted Worker)`, and `Remote Machine` in order; the measured selection is `Cloud`. [Branch](cursor-shots/10-branch.png) includes search and a checkmark on the current branch.
- The input box is approx. `608 × 106 px`, border radius approx. `20 px`, light background approx. `#FFFFFF`, default hairline approx. `1 px` `#F1F1F1`, and shared PromptInput defaults to `box-shadow: none`. Placeholder text is `Plan, Build, / for skills, @ for context`, starting approx. `13 px` from the left at `15 / 24 px` in tertiary color.
- At the bottom left is a circular `+`, approx. `24 px` in diameter, with its left edge `9 px` from the box. On the right, in order: [Auto ▾](cursor-shots/11-model.png), mic, and an approx. `24 px` black circular voice-waveform button inset approx. `9 px` from the right edge. Screenshots reflect a blank account state showing only Auto; model and effort labels vary with selection.
- Chips sit approx. `12 px` below the box, approx. `28 px` tall, border radius approx. `14 px`, horizontal gap approx. `8 px`, text `13 / 18 px`. Measured chips are `Set up Environment` → `Plan New Idea ⇧Tab`. Source code also generates `Multitask` and `Run in Cloud` under corresponding conditions, positioned before or after drafts respectively.

## F. Chat Body, User Bubble, and Trace

This section covers the Glass layout in the bundle. Widths were verified against `agent-panel-constants.js`, `glass-chat-max-width.js`, and `agent-conversation-composer-layout.js`.

- The base max width of the chat column is `780 px`, overridable by `cursor.chatMaxWidth`. Paths reserving a scrollbar gutter add `8 px` on each side. The transcript host supplies `16 px` horizontal padding. Standard non-user rows can add `--conversation-glass-corner-rule` (`12 + 1 = 13 px`) on both sides. An auxiliary compact layout can enforce an extra `560 px` cap on bubbles. Final edges depend on container width and layout branch.
- User bubbles hug content and support right alignment. Shared bubbles use `border-radius: 20px`, adjacent corners on consecutive bubbles `6 px`, padding `8px 12px`, and the same `15 / 24 px` font as body text. Width rules are `calc(100cqi - 82px)` for agent content and `calc(100% - 82px)` for user bubbles when sticky human layout is active. The project path can also reserve opposite-side whitespace via `clamp(0px, (100% - 480px) * .4, 20%)`, with at least `32 px` on the user side. Bubble background comes from `--glass-chat-bubble-background` (or `--glass-project-chat-bubble-background` in project layouts, with some shared renderers falling back to elevated). The editing container uses `blur(10px)`, `0 1px 2px rgba(0,0,0,.05)`, and a `1 px` tertiary border that upgrades to secondary on focus.
- Assistant body is `15 / 24 px`; tool and process metadata use lower color tiers. Markdown constants include `8 / 18 px` list spacing before/after, `8 px` list item spacing, `4 px` heading bottom margin, and `12 px` embedded block top margin. Base transcript row gap falls back to `8 px` and standard block gap to `16 px`, overridable by density branches.
- Thinking blocks support the streaming `Thinking` state and completed `Thought` plus seconds or `briefly`. Blocks with body content are expandable; title-only thoughts render as a single line. The renderer manages disclosure state and toggles expansion. Cloud initialization states in the bundle include `Preparing request`, `Setting up environment`, and `Environment ready`. Completion copy uses `Done` or `Worked for …`, which can also appear inside the timestamp tooltip. Standalone `Worked` row display, chevron hover, and expanded pixel dimensions in a live transcript were not verified at runtime.
- The turn action bar supports thumbs up/down feedback, copy, reply, fork, and relative timestamp; the visible subset depends on capabilities and final-message state. Action row gap is `4 px`. Relative timestamps appear on hover by default and remain visible in specific final-turn layouts. Glass timestamps use the `14 px` tool font size. Timestamp tooltips can show both absolute time and elapsed work duration. When only trailing widgets are present, Glass applies `margin-inline-start: -6px` to compensate for first-item alignment.

## G. Bottom Chat Composer

- The standard follow-up placeholder is `Send follow-up`. The shared PromptInput editing area has a max-height of `200 px` and handles vertical overflow internally. The bottom follow-up uses separate chrome and overlay from the approx. `608 × 106 px` New Chat box, forming two distinct layout entry points.
- Source quantities relevant to horizontal alignment are `16 px` horizontal padding on the transcript host and `13 px` corner compensation on both sides of non-user body content. The `bodyOnComposerEdges` branch adds `16 px` horizontal margin to the lane. Without an open conversation, screenshots could not confirm the final offset from `+` to the body's left edge, how much wider the pill is than the body, single-line frame height, or shadow branch.
- `glass-chat-status-bar` conditionally shows branch, environment/machine, and side-chat origin on the left, and usage on the right. Inside the bar, inline-start padding is `4 px`, top padding `8 px`, bottom padding `2 px`, and when the bar is present the outer bottom leaves an extra `8 px`. Labels use UI `13 / 18 px`.
- Scrolling away from the bottom can reveal `Scroll to bottom`, implemented as a circular icon-only button with `arrow-down`, a matching tooltip, and enter/exit transitions. Exact floating offset was not measured.

## H. Left Floating Message Navigator

`conversation-minimap*` anchors on normal user messages, excluding steers, subscription events, and event notifications. It loads when both `showConversationMinimap` and the `conversation_table_of_contents` feature flag are enabled. The overlay starts at `left: 0` of the chat area, with its right edge aligned to the transcript column's left edge minus `16 px`; the track sits at `top: 50%` with `translateY(-50%)` and a `10 px` slot pitch.

| Component | Source Value |
| --- | --- |
| Individual dash mark | `6 × 2 px`, `10 px` per slot, `8 px` visible vertical gap. Left offset is `tab-container-padding + tab-editor-panel-padding-start + 1px`, falling back to `8 + 5 + 1 = 14 px` |
| Active and proximity | Active mark uses `--cursor-icon-primary`. Others start from quaternary icon color and mix in more primary as proximity increases, up to `60%`. Keyboard focus brightens the mark |
| Preview anchor | Right top-aligned `right-start`, offset `-8 px`, hover group open/close delay both `0 ms` |
| Preview copy | User message plus a markdown-stripped reply summary. The reply selects the first non-empty meaningful line of the turn's last assistant markdown block, truncated to `160` characters; preloaded user text is capped at `280` characters |
| Preview typography | Content max-width `280 px`, vertical gap `4 px`, each section clamped to `3` lines. Text is `12 / 16 px`: user segment `500` / primary, reply segment `400` / tertiary. TooltipLayer uses `8 px` tooltip radius and popup shadow |

## I. Keyboard Shortcuts

![Settings tooltip shortcut](cursor-shots/12-settings-kbd.png)

Locally this renders `Settings` followed by separate `⌘` and `,` keycaps. When settings are open, the same component replaces the label with `Close Settings`. Only hovering the gear icon was tested here. The `sm` box is `16 px` tall, `16 px` wide for single glyphs, and for text keys `min-width: 16px` with `3 px` left/right padding expanding as needed. Standard `md` is `18 × 18 px` and `lg` is `20 × 20 px`.

- `sm` font size is `11 px`, inner line-height `18 px`, inherited weight, background `--cursor-bg-tertiary` (approx. `#F5F5F5` in screenshots), `0 px` border, `2 px` radius. Intra-chord key gap is `2 px`; outer gap between chords is `6 px`.
- Tooltip text is `13 / 18 px`, `400`. Gap between label and shortcut is `12 px`. The Settings tooltip frame is approx. `114 × 28 px`, padding approx. `5px 9px`, radius `8 px`, elevated background. Shared tooltip padding token falls back to `6 px` top/bottom and `10 px` left/right.
- Default popup shadow is `0 3px 8px, 0 2px 5px, 0 1px 1px`, with all three layers using `--cursor-shadow-secondary`, resolving from the base token to `rgba(0,0,0,.12)`.
- Menus support standalone trailing shortcut text or keycap rendering depending on the passed shortcut and component variant. The New Chat CTA `⇧Tab` was measured as plain compact text.

## J. Context Utilization Ring

The default SVG in `context-utilization-ring.react.js` is `14 × 14 px`, center `(7,7)`, radius `5 px`, stroke `2 px`, outer stroke diameter `12 px`, leaving `1 px` on each side inside the SVG bounds. Track color is `--cursor-text-tertiary` × `0.28`, progress is `--cursor-text-secondary`, drawn clockwise from 12 o'clock. The bottom bar uses `prominent` (`0–100%`), while the shared `subdued` variant caps arc length at `90%`.

It renders on the bottom right only when context data is available. The tooltip appears above with title `<percent> context used` and, when computable, `<used> / <total> tokens`. The legacy indicator can also render a single line `<percent> · <used> / <total> context used`. When the analysis panel is available, a `Show context usage` hint appears; report preview copy in source includes `Context Usage`, `<percent>% Full`, `<used> / <total> Tokens`, and `View Report`. Another ring of the same shape uses the tooltip `Usage <percent>` to represent plan usage.

## s1code Implementation Recommendations

Adopt three independently tunable layout baselines: **fixed left action slot, centered body column, and flexible bottom toolbar**. The values below can serve directly as initial tokens for s1code. Reserve dedicated slots for menu icons and chat status dots, and render the timestamp column with tabular numerals.

| Token | Value |
| --- | --- |
| `font-ui-size`, `font-ui-line` | `13px`, `18px` |
| `font-chat-size`, `font-chat-line` | `15px`, `24px` |
| `font-inline-code-scale` | `0.9em` |
| `text-secondary-alpha`, `text-tertiary-alpha`, `text-quaternary-alpha` | `.74`, `.62`, `.36` |
| `stroke-subtle-alpha`, `stroke-hover-alpha` | `.08`, `.12` |
| `sidebar-width`, `sidebar-chrome-height` | `260px`, `40px` |
| `sidebar-row-height`, `sidebar-row-radius`, `sidebar-row-gap` | `30px`, `8px`, `2px` (based on measured top action row) |
| `sidebar-leading-box`, `sidebar-status-dot`, `sidebar-time-width` | `14px`, `6px`, `26px` |
| `menu-row-height`, `menu-radius` | `30px`, `12px` |
| `new-chat-width`, `new-chat-height`, `new-chat-radius` | `608px`, `106px`, `20px` |
| `composer-icon-target`, `composer-editor-max-height` | `24px`, `200px` |
| `chat-column-max`, `chat-column-padding` | `780px`, `16px` |
| `user-bubble-padding`, `user-bubble-radius` | `8px 12px`, `20px` |
| `transcript-row-gap`, `transcript-block-gap` | `8px`, `16px` |
| `minimap-mark`, `minimap-pitch`, `minimap-preview-max` | `6px × 2px`, `10px`, `280px` |
| `kbd-size`, `kbd-radius`, `kbd-gap`, `tooltip-radius` | `16px`, `2px`, `2px`, `8px` |
| `context-ring-size`, `context-ring-stroke`, `context-track-opacity` | `14px`, `2px`, `.28` |
