# Settings

| Kept with | Holds | Code |
| :--- | :--- | :--- |
| This device | Looks, notifications, send key, diff view, update channel | `app/src/features/settings/prefs.ts` |
| A machine | How agents work, git, worktrees, archive periods. One `settings.json` in its data directory | `crates/s1-protocol/src/settings.rs` |
| A workspace | Only the values that differ from the machine | `project_chat_defaults` and similar maps in the same file |

Pages are in `app/src/features/settings/pages/`. Layout rules are in [FRONTEND.md](./FRONTEND.md#settings).

## Adding a setting

1. Decide who keeps it. If two devices should agree, it belongs to the machine.
2. Give it a control. No setting is changed only by editing a file.
3. Write one line: a title and a control. Add a description only when the title cannot say it.
4. Put it on the page that owns the topic. Rare settings go on a subpage, not into a collapsed block.
5. Register the row, so search finds it in both languages.
6. Say when it takes effect: at once, on the next turn or for new chats.
7. A machine setting works per selected machine and is read-only while that machine is offline.

## Rules

- `settings.update` sends patches. The daemon merges them in order and broadcasts `settings_changed`. Show a change at once and take back only that change if the machine refuses it.
- An empty string clears a value. An invalid one returns `invalid_params` with the field.
- If `settings.json` cannot be parsed, the daemon starts with defaults and keeps the file as `settings.json.invalid`.
- If device preferences cannot be read, never write over them. Offer a retry and let the user continue.
- The Archive periods and the "Move to Done" rules apply to all machines at once, because the Done list mixes them. Show "Mixed" when machines differ and name the ones that cannot be changed.

## Agents and accounts

- An account is a provider instance: its own sign-in, folder, arguments, models and defaults, and nothing inherited from another account. Changing accounts means picking another model. It never happens by itself, not even when a limit is used up. Only a Project moves its chats, to its fallback model.
- Codex accounts share sessions and configuration with the original `CODEX_HOME` and keep only `auth.json`, its lock and the model cache apart. Every other agent gets a separate folder.
- After a configuration change the daemon probes again. Idle chats reconnect on their next turn and running ones finish first.
- Sign-in state comes from the agent itself, never from an exit code or from a readable model list.
- Install only with the vendor's own script.
- Agent updates appear on the Agents page only. An update waits five seconds for a busy agent and then fails with a reason.

- Which model does light, standard and heavy work or a review is kept per machine (`work_models`) and can differ per Project. The Project's row wins.

## Usage

- Costs are estimates from public prices. A total that lacks a price is marked. Unknown is "—", never zero.
- Limits show what the agent reported. Do not infer a plan or a missing window.
- Claude Code, Codex, `agy` and Grok Build usage is read from their local logs, so it includes work done outside s1code. Two machines or accounts that share a log folder count once.

## Machines

- One dialog adds a machine by SSH, S1 Connect or a link, and all three end on the same page with one next step. Cancelling halfway leaves nothing in the list.
- The order of connection ways is their priority. Changing it does not interrupt a chat. Each way can be used alone or stopped on this device, but one always stays in use.
- Signing in again must reach the same machine identity.
- Removing a machine acts at once on this device. It also withdraws this device's access there, removes the service s1code installed over SSH when nobody else uses it, and leaves chats and files alone.
- Who may use a machine and what agents on other machines may do there are two sections. Removing a device takes away both.
- The rule for new devices (allow, or ask first) never touches devices the machine already knows. The switch that keeps all other devices out does not forget them.
- Permissions shown are the ones the machine granted, not the ones requested.

## Worktrees and archive

- Cleanup is on by default only for cases that cannot lose work: the chat was deleted, the branch was merged, or the chat is done without changes. Removal by age is off.
- Build caches are removed only when git ignores the whole folder and nothing in it is tracked.
- Before a shorter deletion period takes effect, say how many chats it deletes now.

## Updates

- Updating s1code covers this app and every linked machine in one task. A machine that fails does not hold up the others. Only a failed download of this app stops the batch, because a machine must not run ahead of the app.
- A restart waits for the user's click and asks again only when it would interrupt a chat.
- Switching channels never downgrades.
