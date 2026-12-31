# Interface

What the interface should do and why. Values live in code and `cargo xtask lint` guards the mechanical rules, so neither is repeated here. The bridge to Rust is in [ARCHITECTURE.md](./ARCHITECTURE.md#client).

## Principles

1. **The answer is the page.** The agent's answer is the largest and darkest text. Reading, searching, editing and running are single gray lines.
2. **Detail on request.** A finished turn folds into one line, then its phases, then single steps, then output. Start at the smallest useful level.
3. **One ink.** Text levels, fills and lines are one color at different strengths. Hue has a meaning: amber needs you, green is added, red is removed or failed, blue is a link. A vendor's color only identifies the vendor. Brand color never marks a status.
4. **Few containers.** Content to read sits in a `well`. Something to act on is a `panel`. Menus and popovers are `floating`. All three are in `app/src/ui/styles.ts`.
5. **Say it once.** If an icon or a color already shows a state, do not add a word or a row for it. The reason goes into the tooltip and the accessibility label.
6. **Nothing jumps.** Reserve the space, change values in place and keep old content while refreshing.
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
- "Workspace" means a folder. "Project" means a chat that leads others. Never mix the two words.
- A chat takes its final place when the user submits it, and nothing else moves when the machine confirms.
- "Done" is the only word for finished chats.

### Chat

- A step reads `verb object`. Add a suffix only for changed line counts or for an outcome that makes the line untrue. No match counts, no timings, no type icons.
- Title, steps and details share one left edge. Order and frames show nesting, indentation does not.
- One send and everything that follows is one turn with one `Worked for` line. Steering messages stay visible after it folds. `/compact` typed by the user is its own turn.
- The running step's title shimmers. Nothing else moves.
- A failed command says so only when opened. Judge failure by structured status, never by words in the output.
- Subagents and task lists are the only rows with an icon, because they matter more than a tool call.
- Only the user's own scrolling stops following the end. Growing content does not.
- Loading older messages keeps the line being read in place.

### Project chat

The main chat of a project is messages, cards and one status line, drawn by `app/src/features/workstream/chat/`. The ordinary chat never asks about projects: its caller passes a `Display`.

- One rule (`messages.ts`) says what is a message, while a turn runs and after it. When in doubt, show it.
- Believe the phase an agent reports. Until the kind is known, the status line says a reply is being written.
- The status line names the kind of step, never a command, file, count or time. The answer takes its place.
- Only what is visible takes space. Controls float in the gap under a message.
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

- The tool rail opens summaries. The workbench holds the detail. One switch controls the rail and nothing else closes it.
- The panel shows one next action, under the row it belongs to: answer an approval, fix a conflict or check, git, merge, clean up.
- `s1-client-core` decides what can be merged and what comes next. TSX does not.
- Confirming replaces the button in place, at the same height. Destructive work never runs on a double press.
- Refreshing is silent. It does not disable buttons, clear content or insert a row.
- What the user opened stays open through refreshes, recycled rows, tabs and chats (`keptOpen`). Long text folds only when it is longer than the page it sits in.
- A running check turns and counts up. The time comes from the check itself, not from when it was read.

## Status

| State | How it shows |
| :--- | :--- |
| Online | Normal ink |
| Reconnecting or offline | The machine icon turns amber. The reason is in the tooltip |
| Needs the user (sign in, incompatible version, refused) | One line with the reason and the action |
| Nothing was ever read | One sentence in the empty panel. Never an endless "Loading" |

A short reconnect has a grace period. Afterwards check that data is fresh and controls work: old text can still be on screen.

## Feedback

- Success shows where it happened. A failure shows on the control that was pressed (`app/src/ui/failure.tsx`) and the value goes back.
- The top notice is for something the user just did that left no trace: a copy from a menu, an undo, a failure whose control is gone. One at a time.
- What can be undone runs at once and offers undo. What cannot asks first.
- Status text replaces the row's description.
- A button whose label changes takes the width of its longest label (`labels`).
- Loading shows a skeleton of the same height, once.

### Closing

- Panels (sidebar, workbench, tool rail, floating chats) close only by their own control, their shortcut or `Esc`.
- Popovers and menus close on an outside press or `Esc`, and close only themselves.
- A dialog closes on an outside press unless something would be lost. Pass `sticky` for that. Cancel and `Esc` always work.

## Style

### Color

Tokens are in `app/theme.json`, each with a light and a dark value. Features choose a `tone` or a role, never a color.

- `fg-1` main, `fg-2` secondary, `fg-3` step verbs and group titles, `fg-4` metadata. `prose` is only for the agent's answer.
- `warning` waits for you, `success` is done or added, `destructive` is failed or removed, `focus` is running, `fresh` is unread.
- `material-*` belongs to the model picker, `usage-*` to usage charts, `ansi-*` to terminals.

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

- Render text with `Txt`. Every size has one baseline in every language, so never move a label or icon by a pixel.
- Long labels truncate and show in full on hover. Paths and branches truncate in the middle.

### Press and pointer

- Buttons shrink on press. Rows, tabs and menu items do not, nor does a button that opens something (`opensPopup`).
- No press changes a fill or an opacity.
- Every control keeps the arrow. Only links that open a URL or a reference show the hand.

### Focus

- `focusRing` is drawn inside the control. A focused text field gets a darker border. The chat composer shows no ring.
- Move focus to a button only when the keyboard opened the surface, and give it back on close.
- `Tab` order is the order of the view tree, so what comes first on screen comes first in code.

### Popups

- Menus fit their content between 160 and 320 px. Other popups take `small`, `medium` or `large` from `panelWidths`.
- In one menu either every row has an icon or none does.
- A tooltip has two lines at most. A trigger with a hover card gets no tooltip.
- A trigger with a context menu uses the read-only `HoverCard` from `Tip`, because an interactive one swallows the right click.

### Settings

- A page covers one topic in a column of 760 px. A row is one title and one control on one line.
- The machine picker sits beside the title, only where there is a choice.

### Motion

- Motion explains where something went. First load, reconnect, switching chats and reduced motion go straight to the end state.
- Use the helpers in `app/src/ui/motion.tsx`. Popovers and menus only fade.
- A row that leaves and the rows that close the gap move in one layout pass.
- After something moved by itself, a press is ignored for a moment.

## Copy

- A key says what the text is for (`approval.allowOnce`). One sentence is one key. Never join pieces in code.
- Short words, no jargon, no internal names. If a title needs a second sentence, rewrite the title.
- Counts use `.one` and `.other`. Times come from `app/src/i18n`.

## NSH traps

Component names follow the pinned NSH version. The website documents unreleased `main`, so read the installed crate.

- On macOS the first style a view gets is not animated. Browsers do animate it, so the preview hides this. Keep a zero-length transition at rest.
- `animateLayout` also moves the siblings of every ancestor. Avoid it beside content that changes size. A list that follows its end jumps: use `FoldInto`.
- A menu, popover or tooltip is its own window on desktop. A size change is visible at once, and `margin` counts from the screen edge.
- `List` recycles rows. Read row data without a dependency (`heldRow`), or streaming rebuilds the row and restarts its animations.
- An effect runs again when a dependency changes, even if the derived value did not. Wrap the source in `computed`.
- Set `bounces` only when the content is longer than the view. macOS bounces it otherwise.
- A right click outside an open popover only closes it.

## Checking a change

Look at it in the [preview](./DEVELOPMENT.md#preview) at three widths, in light and dark, in both languages. Then try undo, reload and reconnect.
