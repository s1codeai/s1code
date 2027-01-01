# Interface

What the interface should do and why. Values are in code and mechanical rules in `cargo xtask lint`. The bridge to Rust is in [ARCHITECTURE.md](./ARCHITECTURE.md#client).

## Principles

1. **The answer is the page.** The agent's answer is the largest and darkest text. Reading, searching, editing and running are single gray lines.
2. **Detail on request.** A finished turn folds into one line, then its phases, then single steps, then output. Start at the smallest useful level.
3. **One ink.** Text levels, fills and lines are one color at different strengths. Hue has a meaning: amber needs you, green is added, red is removed or failed, blue is a link. A vendor's color only identifies the vendor. Brand color never marks a status.
4. **Few containers.** Content to read sits in a `well`. Something to act on is a `panel`. Menus and popovers are `floating`.
5. **Say it once.** If an icon or a color already shows a state, do not add a word or a row for it. The reason goes into the tooltip and the accessibility label.
6. **Nothing jumps.** Reserve the space, change values in place, and keep old content and working buttons while refreshing.
7. **Open first, load later.** A press responds in the same frame. A late reply never reopens, overwrites or takes focus.
8. **English first.** It is the longer language. Check `zh-CN` after it.

## Layout

| Width | Sidebar | Workbench |
| :--- | :--- | :--- |
| 900 and up | Fixed | Beside the chat if both get 360 px, otherwise over it |
| 600–899 | Fixed, narrower | Over the chat |
| Below 600 | Drawer | Over the chat. Menus open as bottom sheets |

- Chat, composer and dock share one center line. Size inside a panel comes from container queries (`@[360px]:`), never from measuring and writing back.
- When a layout switches, move the same view. Do not rebuild it.
- Panels remember tabs, scroll position and width per chat. A link to a line wins over the remembered position.
- Touch targets are at least 44 pt on narrow screens.

### Sidebar

- A row starts with one status mark and ends with one link mark and the time. No status words, no counts of children.
- Status order: needs you, working, failed, waiting, unread, draft, idle. Link mark order: pull request, issue, cloud.
- Hovering shows one card, which follows the pointer from row to row. It reads local state only.
- The same repository on several machines is one group. The user picks a machine in the draft, not in the sidebar.
- "Workspace" means a folder. "Project" means a chat that leads others. Never mix them.
- A chat takes its final place when the user submits it, and nothing else moves when the machine confirms.
- "Done" is the only word for finished chats.

### Chat

- A step reads `verb object`. Add a suffix only for changed line counts or for an outcome that makes the line untrue. No match counts, no timings, no type icons.
- A tool call names its tool in words, then the main argument.
- Title, steps and details share one left edge. Order and frames show nesting, indentation does not.
- One send and everything that follows is one turn with one `Worked for` line. Steering messages stay visible after it folds. `/compact` typed by the user is its own turn.
- The running step's title shimmers. Nothing else moves.
- A failed command says so only when opened. Judge failure by structured status, never by words in the output.
- Only subagents and task lists have an icon.
- Only the user's own scrolling stops following the end. Growing content does not.
- Loading older messages keeps the line being read in place.

### Project chat

The main chat of a project is boxes, cards and one status line, drawn by `app/src/features/workstream/chat/`. The ordinary chat never asks about projects: its caller passes a `Display`.

- One rule (`messages.ts`) says what is a message, while a turn runs and after it. When in doubt, show it.
- Believe the phase an agent reports. Until the kind is known, the status line says a reply is being written.
- The status line names the kind of step, never a command, file, count or time. The answer takes its place.
- One message is one box (`projectBubble`): the project left, the user right, one corner radius for every box. The time stands above what the user says and after a pause.
- Controls sit beside the box on its last line and stay in view while a long message is cut. Sent messages are not edited.
- A mention of a chat, file or page is one small tag. The chats a message comes from are its last words.
- Above the composer: only what waits for the user. Background work shows nowhere.
- What it or its chats ask is a card where it came up. The answer folds it into a line.
- Only words sent under the quote answer a card.
- Number keys reach the newest card on screen, a chip those out of sight.

### Composer

- Above it: requests that need an answer now (cards in a project's chat), then one row of small chips. No full-width banners.
- Under it: workspace with machine, branch and worktree, model.
- Uploads, sends and retries never lock the text field. A message shows at once and says what it still waits for.
- A model choice is a preview until the next message is sent.
- A draft survives switching chats, machines and restarts. A failed send comes back whole, with its attachments.
- While the user types, a new question waits as a chip.

### Approvals

- Dock and card name who asks, show the full command or path and keep the buttons in view. Deny is on the left, "allow once" is the one filled button.
- Requests of subagents appear in the parent chat. There is no inbox across chats.
- A subagent's question goes to its parent agent first and to the user only if the parent does not answer.
- Deletions never offer "allow for this session".
- Offline: buttons are disabled and the tooltip says why.

### Workbench and tools

- The tool rail opens summaries. The workbench holds the detail.
- The panel shows one next action, under the row it belongs to: answer an approval, fix a conflict or check, git, merge, clean up.
- `s1-client-core` decides what can be merged and what comes next. TSX does not.
- Confirming replaces the button in place, at the same height. Destructive work never runs on a double press.
- What the user opened stays open (`keptOpen`). Text folds only past a page. A check has its own time.

## Status

| State | How it shows |
| :--- | :--- |
| Online | Normal ink |
| Reconnecting or offline | The machine icon and one icon beside a panel's title turn amber. The reason is in the tooltip |
| Needs the user (sign in, incompatible version, refused) | One line with the reason and the action |
| Nothing was ever read | One sentence in the empty panel |

A short reconnect has a grace period.

## Feedback

- Success shows where it happened. The pressed control shows a wait of over 150 ms and a failure, and the value goes back.
- The top notice is for something the user just did that left no trace: a copy from a menu, an undo, a failure whose control is gone. One at a time.
- What can be undone runs at once and offers undo. What cannot asks first.
- Status text replaces the row's description.
- A control whose text changes is as wide as its longest text (`labels`).
- The first read shows a skeleton of the same height, once. Never say "none" before the answer.

### Closing

- Panels (sidebar, workbench, tool rail, floating chats) close only by their own control, their shortcut or `Esc`.
- Popovers and menus close on an outside press or `Esc`, and close only themselves.
- A right click that closes a popover opens no menu. `PassivePopover` lets it through.
- A dialog closes on an outside press unless something would be lost. Pass `sticky` for that. Cancel and `Esc` always work.

## Style

### Color

Tokens are in `app/theme.json`, each with a light and a dark value. Features choose a `tone` or a role, never a color.

- `fg-1` main, `fg-2` secondary, `fg-3` step verbs and group titles, `fg-4` metadata. `prose` is only for the agent's answer.
- `warning` waits for you, `success` is done or added, `destructive` is failed or removed, `focus` is running, `fresh` is unread.

### Controls

Height decides radius, padding and icon together (`control` in `app/src/ui/control.ts`).

| Height | Icon | Use |
| :--- | :--- | :--- |
| 20 | 12 | Marks inside chips and tags |
| 24 | 16, or 14 beside 12 px text | Panel toolbars, actions on a row |
| 28 | 16 | Title bars, settings, dialogs, fields, menu rows |
| 32 | 16 or 18 | Navigation and picker rows |
| 36 | 16 or 18 | Floating round buttons |

- Controls in one row have one height, given by `ControlRow`. Neighbouring icons are 28 apart.
- Nested corners: inner radius = outer radius − gap. If it does not fit, change the gap.
- Capsules are for shapes without text and for the composer.
- Icons line up by their center, text by its edge. The hover fill follows from that. Icons on the right edge of the sidebar, panels and title bars sit 22 px from the edge.
- The whole hover fill is pressable. A row with its own buttons fills only the pressable part.

### Text

- Render text with `Txt`: every size has one baseline in every language.
- Long labels truncate and show in full on hover. Paths, branches and names in controls truncate in the middle (`cut`).

### Press and pointer

- Buttons shrink on press. Rows, tabs and menu items do not.

### Focus

- `focusRing` is drawn inside the control. A focused text field gets a darker border. The chat composer shows no ring.
- Move focus to a button only when the keyboard opened the surface, and give it back on close.
- `Tab` follows the view tree, so what comes first on screen comes first in code.

### Popups

- Menus fit their content between 160 and 320 px. Other popups take `small`, `medium` or `large` from `panelWidths`.
- An open menu keeps its place, width and row count. Pass `wide` if rows arrive later, `values` or `labels` if a text changes.
- Each menu level lights one row, for pointer and keys alike. Gaps, separators and labels keep it lit.
- A row stays lit while its menu is open.
- A thing has one list of rows for right click, `…`, title and card. Each row also has a visible control.
- Every action (`MenuItem`) has its own icon, a choice (`ChoiceItem`) only a check. Agents, machines and files show their own mark.
- Leave out what cannot work now. `…` ends a row that asks first. Red is for what cannot be undone, and comes last.
- A tooltip has two lines at most. A trigger with a hover card gets no tooltip.
- A trigger with a context menu uses the read-only `HoverCard` from `Tip`, because an interactive one swallows the right click.

### Settings

- A page covers one topic in a column of 760 px. A row is one title and one control on one line.

### Motion

- Motion explains where something went. First load, reconnect, switching chats and reduced motion go straight to the end state.
- Use the helpers in `app/src/ui/motion.tsx`. Popovers and menus only fade.
- A row that leaves and the rows that close the gap move in one layout pass.
- After something moved by itself, a press is ignored for a moment.

## Copy

- A key says what the text is for (`approval.allowOnce`). One sentence is one key. Never join pieces in code.
- Short words, no jargon, no internal names. If a title needs a second sentence, rewrite the title.
- Times come from `app/src/i18n`.

## NSH traps

The NSH website documents unreleased `main`. Read the installed crate.

- On macOS the first style a view gets is not animated. Browsers do animate it, so the preview hides this. Keep a zero-length transition at rest.
- `animateLayout` also moves the siblings of every ancestor. Avoid it beside content that changes size. A list that follows its end jumps: use `FoldInto`.
- A menu, popover or tooltip is its own window on desktop. A size change is visible at once, and `margin` counts from the screen edge.
- `List` recycles rows. Read row data without a dependency (`heldRow`), or streaming rebuilds the row and restarts its animations.
- An effect runs again when a dependency changes, even if the derived value did not. Wrap the source in `computed`.
- Set `bounces` only when the content is longer than the view. macOS bounces it otherwise.

## Checking a change

Look at it in the [preview](./DEVELOPMENT.md#preview) at three widths, in light and dark, in both languages. Then try undo, reload and reconnect.
