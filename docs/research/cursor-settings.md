# Cursor Settings Desktop Research

Environment: Cursor 3.32.10 on macOS, 1920 × 1080, 1× display scale, with Cursor in light appearance. On this machine, Settings can be entered from both the Agent Window and the classic IDE, with differences in sections and grid layout. Dimensions are based on screenshots of a 1280 px wide window. Values marked "estimated" come from visual or edge measurements; colors come from composited screenshot pixels and are affected by window transparency and desktop wallpaper.

## 1. Opening and Closing

- **Agent Window**: Entered via the bottom-left gear icon or ⌘,, or from macOS menu Cursor → Settings. Opens on General by default with the caret placed in the search box. Settings reuses the current window: the left sidebar and main content switch to Settings while the bottom account entry and gear remain. Click Back at the top-left to return to the previous view. In testing, ⌘⇧J did not open Settings in this window. [Gear entry](shots/cursor/01-general-entry.png) · [⌘, result](shots/cursor/15-shortcut-command-comma.png)
- **Classic IDE**: Entered via the top-right gear icon, ⌘⇧J, or menu Cursor → Preferences → Cursor Settings. The menu labels Cursor Settings as ⌘, and VS Code Settings as ⌘⇧,. Cursor Settings itself is an editor tab defaulting to General and can be closed via the × on the right side of the tab. Agents Window at the top-right switches to the Agent Window. [IDE tab](shots/cursor/16-ide-general-top.png) · [Top-right gear](shots/cursor/28-ide-gear-entry.png) · [Menu path](shots/cursor/27-ide-menu.png)
- Dropdown menus can be dismissed with Esc. No values were changed during testing.

## 2. Overall Layout

### Agent Window

| Region | Dimensions & Arrangement |
| --- | --- |
| Left sidebar | 260 px wide, including a 1 px divider on the right edge. Back sits after the traffic lights; Search Settings is at x=8, y=83, 243 px wide × 28 px tall. |
| Navigation | First item at y=129; active highlight is 243 px wide × 30 px tall, 32 px pitch, approx. 8 px radius. Icons are approx. 14 px starting at x=17; labels start at x=40. External links have a small arrow after the title. No section headings; account entry is pinned to the bottom. |
| Content | Occupies the remaining width to the right of the sidebar. Standard cards are 680 px wide, spanning x=430 to 1110 with approx. 170 px margins on each side (measured at this window width). The right pane scrolls independently with the scrollbar flush to the right window edge. |
| Typography | Page title approx. 17 px / 22 px medium; section headings approx. 12–13 px / 18 px; row titles, descriptions, and control labels approx. 13 px / 19 px regular. Page titles and section headings are indented 8 px from card edges. All values estimated. |
| Cards & spacing | Standard cards have approx. 12 px radius, light gray fill, and no prominent stroke. Horizontal row padding is approx. 12 px. Measured two-line row height is approx. 61 px, growing when descriptions wrap. Dividers are approx. 1 px, inset to match padding. Spacing is approx. 26 px from a card to the next section label and approx. 8–10 px from label to card. |

### IDE

- At 1280 px panel width, navigation spans x=48 to 248 (200 px wide) and content spans x=296 to 1232 (measured 936 px wide), with a 48 px gap. The panel top retains approx. 48 px right padding and 20 px top padding. When the editor narrows to approx. 660 px, navigation collapses automatically to an approx. 28 px icon rail, hiding labels and search while cards shrink to approx. 560 px. [Narrow layout](shots/cursor/16-ide-general-narrow.png)
- Wide layout places the account and plan summary at the top of the nav, followed by Search settings at approx. 200 × 29 px. Navigation has no group titles and uses horizontal rules to separate four groups. Item pitch is approx. 25 px, selected height approx. 24 px, icons approx. 12 px, labels approx. 13 px.
- Cards retain 12 px horizontal inset, approx. 61 px two-line rows, 1 px inset dividers, and approx. 12 px radius. Titles are approx. 18 px semibold, with generous vertical whitespace between cards and section titles. Content scales with editor width; two width observations are not enough to determine a max-width cap.

## 3. Page-by-Page Structure and Screenshots

### Agent Window

The left sidebar has 13 entries in total: 11 in-window pages and 2 outbound links.

| Sidebar | Top to Bottom |
| --- | --- |
| General | Top blue-gray migration banner with description, pill button, and close icon. Account single-row card; Startup (3 rows); Notifications (4 rows); Extension Security (1 row); Privacy status block and log-out entry. [Top](shots/cursor/01-general-top.png) · [Bottom](shots/cursor/01-general-bottom.png) |
| Appearance | Theme single-row card; Agent Conversations with sliders and toggles; Colors with sliders, swatches, and toggles; Typography mixing steppers, selects, and a diff preview; bottom has four single-row groups: High Contrast, Motion, Fun, Privacy. [Top](shots/cursor/02-appearance-top.png) · [Middle](shots/cursor/02-appearance-middle.png) · [Bottom](shots/cursor/02-appearance-bottom.png) |
| Plan & Usage | Two equal-width plan cards side by side, approx. 16 px apart; upgrade card uses a pale blue fill and thin blue border. Below is a full-width quota card with percentage as the primary visual and a thin progress bar anchored at the bottom; additional usage section shows balance, actions, and limit. [Page](shots/cursor/03-plan-usage-bottom.png) |
| Agents | Conversation, Third-Party Imports, Context and Tools, Execution and Approvals, Terminal and Editing. Run Mode pairs a wrapping left description with a wider right dropdown and an inline help link; Computer Use shows an in-card empty state. [Top](shots/cursor/04-agents-top.png) · [Middle](shots/cursor/04-agents-scroll.png) · [Bottom](shots/cursor/04-agents-bottom.png) |
| Remote Control | Page title with a one-line description. Separate cards for This computer, Paired devices, Other computers, and Self-Hosted Workers; Connected is an inline green status badge. Paired empty state keeps the left/right row layout with the action on the right. [Page](shots/cursor/05-remote-control-top.png) |
| Cloud Agents ↗ | Navigation entry with external-link indicator. [Hover](shots/cursor/06-cloud-agents-hover.png) |
| Models | Two single-row config cards at top, followed by a 28 px search box spanning the list top beside a refresh icon. Model names and right-side toggles form dense approx. 44 px rows, closing with Show more and a collapsible API Keys entry. [Top](shots/cursor/07-models-top.png) · [Bottom](shots/cursor/07-models-bottom.png) |
| Voice | First card mixes master toggle, selects, voice preview icon, and keyword tag input. Four Status Chimes rows each place a standalone preview icon before the toggle. [Page](shots/cursor/08-voice-top.png) |
| Source Control | Pull Requests, Attribution, Branches, Worktree Cleanup, Cursor-Managed Worktrees. Worktree cleanup description sits outside the card under the section title; an empty worktrees list leaves a short hint. [Top](shots/cursor/09-source-control-top.png) · [Bottom](shots/cursor/09-source-control-bottom.png) |
| Browser & Network | First card holds browser target and three toggles. In the Network card, the domains row places two text actions side by side on the right; diagnostics keeps one action. [Page](shots/cursor/10-browser-network-top.png) |
| Code Intelligence | Tab, Codebase, Ignore Files, LSP. Long descriptions wrap automatically; Ignored Files uses a narrow text box on the right. [Top](shots/cursor/11-code-intelligence-top.png) · [Bottom](shots/cursor/11-code-intelligence-bottom.png) |
| Beta | Single 3-row card: dropdown, toggle, dropdown. The two update-related descriptions wrap naturally. [Page](shots/cursor/12-beta-top.png) |
| Docs ↗ | Navigation entry with external-link indicator. [Hover](shots/cursor/13-docs-hover.png) |

### IDE

The left sidebar has 13 entries: 9 embedded settings pages plus 4 navigation jumps (VS Code Settings, Cloud Agents, Customize, Docs). Standalone Appearance and Remote Control sections appeared only in the Agent Window screenshots in this capture.

| Section | Structure & Screenshots |
| --- | --- |
| VS Code Settings ↗ | Opens another editor tab with search and a User/Workspace switcher at top and the classic category tree on the left. [Jump result](shots/cursor/19-ide-vscode-settings.png) |
| General | Migration banner, Account, Preferences, Layout, Startup, Notifications, Extension Security, Privacy. Layout presents Editor and Agent via two illustrated options, followed by selects, toggles, and a NEW badge. [Top](shots/cursor/16-ide-general-top.png) · [Middle](shots/cursor/16-ide-general-middle.png) · [Bottom](shots/cursor/16-ide-general-bottom.png) |
| Plan & Usage | Two-column plan cards, full-width usage and balance cards. [Top](shots/cursor/17-ide-plan-usage-top.png) · [Bottom](shots/cursor/17-ide-plan-usage-bottom.png) |
| Agents | Adds an Applying Changes group; Terminal and Editing includes additional IDE options. [Top](shots/cursor/18-ide-agents-top.png) · [Middle](shots/cursor/18-ide-agents-middle.png) · [Approvals group](shots/cursor/18-ide-agents-middle-2.png) · [Bottom](shots/cursor/18-ide-agents-bottom.png) |
| Models | Filter area, per-row toggles, catalog expansion, and API Keys. [Top](shots/cursor/20-ide-models-top.png) · [Middle](shots/cursor/20-ide-models-middle.png) · [Bottom](shots/cursor/20-ide-models-bottom.png) |
| Voice | Voice call config card and 4-row chimes card. [Top](shots/cursor/21-ide-voice-top.png) · [Bottom](shots/cursor/21-ide-voice-bottom.png) |
| Source Control | Adds a 4-row Agent Review group. [Top](shots/cursor/22-ide-source-control-top.png) · [Bottom](shots/cursor/22-ide-source-control-bottom.png) |
| Browser & Network | Split into browser automation and network cards. [Top](shots/cursor/24-ide-browser-network-top.png) · [Bottom](shots/cursor/24-ide-browser-network-bottom.png) |
| Code Intelligence | Three groups (Tab, Codebase, Ignore Files), including an Edit entry. [Top](shots/cursor/25-ide-code-intelligence-top.png) · [Bottom](shots/cursor/25-ide-code-intelligence-bottom.png) |
| Beta | Single 3-row card. [Page](shots/cursor/26-ide-beta-top.png) |

### Customize

Open Customize in the General migration banner opens Customize inside the Agent Window. At the top sit the banner, then search and marketplace buttons, followed by a row of pill filters. Content width is approx. 732 px. Rules display counts by source alongside a right-aligned + New secondary button. Rule rows have a left icon, title, optional description, and right ellipsis; single-line rows are approx. 45 px and two-line rows approx. 51 px. MCPs are grouped by connection status at approx. 54 px per row, using icon badges for state, source pills next to the title, and auxiliary actions on the right. Skills reuse the list and + New pattern, truncating long descriptions to one line with Show more below groups. Navigation back uses window history or the bottom-left gear icon to return to Settings. [Skills](shots/cursor/14-customize-entry.png) · [Rules](shots/cursor/14-customize-rules.png) · [MCPs](shots/cursor/14-customize-mcps.png)

## 4. Controls and Interactions

| Control | Observations |
| --- | --- |
| Toggle | Approx. 32 × 20 px capsule track with a white approx. 16 px thumb, positioned on the right when enabled. Vertically centered in two-line settings rows. |
| Dropdown | Approx. 28 px tall, width sized to content, 1 px border, approx. 8 px radius, thin downward chevron on the right. Window Restoration opens approx. 5 px below the trigger, right-aligned, approx. 198 px wide. White surface with subtle shadow, approx. 16 px radius, approx. 5 px padding, approx. 30 px per item. Active value is marked with a gray fill and right checkmark. Dismisses with Esc. [Expanded screenshot](shots/cursor/01-general-expanded.png) |
| Input | Search boxes have an approx. 14 px magnifying glass on the left, with input text and placeholder sharing a baseline; standard inputs use a light gray fill, 1 px border, and approx. 6–8 px radius. |
| Slider & stepper | Slider track is approx. 6 px tall with an approx. 14 px circular thumb, displaying the value beside or below. Steppers arrange minus, value, and plus inside one rounded frame, approx. 112 × 28 px. |
| Button | Secondary buttons use a 1 px neutral outline on a light background, such as Open under Account. Primary buttons use white text on blue, such as Pair a device. Unregister all renders as a small neutral button. Log Out occupies a dedicated bottom action position. |
| Badges & status | Connected is a pale green pill beside the title; Voice keywords are short gray-filled chips with a right ×. |
| Lists & empty states | Models puts filtering, refresh, per-row toggles, and expansion in a single column. Remote Control empty states keep the left title/description with a primary right action; Computer Use and Worktrees use short copy. |
| Radio, checkbox, segmented control | IDE Window Layout uses an approx. 162 × 61 px two-option illustrated segmented control with a darker fill on the active choice. Expanded menus mark the current value with a checkmark. No standalone checkbox groups were observed on main Agent Window pages. |

IDE Browser & Network provides a read-only inline disclosure. Clicking Show on Required Domains appends a compact two-column table (domain and purpose) inside the same card and flips the right-hand label to Hide. Pressing Esc leaves the list expanded; Hide is the collapse trigger. Pairing, sign-in, purchase, and sign-out dialogs were not opened. [Trigger hover](shots/cursor/24-ide-browser-network-hover.png) · [Details expanded](shots/cursor/24-ide-browser-network-details.png) · [After Esc](shots/cursor/24-ide-browser-network-after-escape.png)

## 5. State Effects

Real mouse hover was captured separately for navigation items, standard setting rows, model rows, buttons, toggles, and dropdowns. Dropdown hover shifts the open area from approx. #F0F0F0 to #E5E5E5 with a darker border. Active nav items retain their gray rounded fill, and external links keep their arrow on hover. The initial search box shows a caret and darker border; active dropdown options show a gray fill and right checkmark. Standard setting rows show no background pixel change on hover. Unselected nav hover is approx. #E3E3E2, the Open secondary button hover fill is approx. #E5E5E5, and an enabled toggle shifts on hover from #1680F3 to #1776DE. Pressed frames, transition durations, and system cursor shapes were captured only for some controls (IDE gear shows a pointing hand; detail content area shows the default arrow). Disabled styles were not forced by mutating settings.

[Nav hover](shots/cursor/01-general-hover-nav.png) · [Row hover](shots/cursor/01-general-hover-row.png) · [Toggle hover](shots/cursor/01-general-hover-toggle.png) · [Button hover](shots/cursor/01-general-hover-button.png) · [Dropdown hover](shots/cursor/01-general-hover-select.png) · [Model row hover](shots/cursor/07-models-hover-row.png) · [Keyboard focus](shots/cursor/01-general-keyboard-focus.png)

## 6. Colors and Typography

RGB samples below come from default General screenshots, with sampling regions in parentheses. Subpixel antialiasing affects thin text samples.

| Element | Sample |
| --- | --- |
| Content background | #F8F8F7 to #F9F8F8 (right whitespace) |
| Navigation background | #EDE9E5 to #EEECE9 (empty region below Docs) |
| Selected nav item | #DDDDDD (open area of selected General pill) |
| Body card | #F1F0F0, #F0EFEF (Startup) |
| Divider | Approx. #E5E5E5 (between first two Startup rows) |
| Primary text | #1C1C1C (solid pixels in General title and selected dropdown value) |
| Description text | Approx. #646464 (stroke samples in Tips description) |
| Control accent | #1680F3 (enabled toggle track) |
| Disabled toggle & thumb | #E0E0E0, #FFFFFF |
| Selected menu row | #EDEDED |

The IDE settings region additionally measured white background #FFFFFF, light card #F6F6F6, selected nav #F2F2F2, and divider #EDEDED.

Typography visually matches the macOS system sans-serif; Appearance shows System font as default, and code samples use System monospace. Estimated sizes for navigation, descriptions, and headings are listed in Section 2; plan card names are approx. 18 px semibold, usage readouts approx. 22 px, and plan card eyebrows approx. 11 px uppercase with increased letter spacing.

## 7. Settings Appendix

Controls are labeled as they appear in the screenshots. Dynamic entries such as models and plans reflect this account and version snapshot.

### General

| Setting | Description | Control |
| --- | --- | --- |
| Account | Access account and billing | Open button with external-entry icon |
| Tips | Show rotating tips on empty pages | Toggle |
| Window Restoration | Decide which window to restore at launch | Dropdown |
| Continue Interrupted Agents | Resume agent tasks after reload or restart | Toggle |
| System Notifications | Notify when an agent completes or needs attention | Toggle |
| Warning Notifications | Show low-urgency warnings | Toggle |
| Menu Bar Icon | Control the system menu bar icon | Toggle |
| Completion Sound | Play a sound on completion or when attention is needed | Toggle |
| Verify Extension Signatures | Verify signatures when installing and loading extensions | Toggle |
| Privacy | Show data-sharing status and provide privacy configuration | Status badge, Configure dropdown |
| Log Out | Sign out of the current account | Button |

### Appearance

| Setting | Description | Control |
| --- | --- | --- |
| Theme | Choose UI appearance or follow system | Dropdown |
| Tool Call Density | Adjust detail density of tool calls in chat | Stepped slider |
| Chat Width | Set maximum width of agent conversations | Slider with current value and endpoint labels |
| Code Block Word Wrap | Wrap long lines in chat code blocks | Toggle |
| Themed Diff Backgrounds | Apply themed diff preview backgrounds | Toggle |
| Hue | Choose UI hue | Slider and circular color swatches |
| Intensity | Adjust tint mix intensity | Slider with percentage |
| Reduce Transparency | Replace translucent surfaces with opaque ones | Toggle |
| Zoom | Adjust window zoom | − / + stepper with percentage |
| Code Font Size | Adjust code and diff view font size | − / + stepper with numeric value |
| UI Font Family | Choose UI font | Dropdown |
| Code Font Family | Choose code font | Dropdown with inline diff preview |
| Font Smoothing | Use system font antialiasing | Toggle |
| Follow System High Contrast | Enable high-contrast appearance with system setting | Toggle |
| Reduce Motion | Reduce UI animations or follow system | Dropdown |
| Give the Agent a Confetti Cannon | Allow the agent to play celebration effects | Toggle |
| Hide Email Address | Partially mask email address in the UI | Toggle |

### Plan & Usage

| Setting | Description | Control |
| --- | --- | --- |
| Current Plan | Show current plan and quota reset time | Summary card, Adjust Plan secondary button |
| Upgrade Available | Show upgrade plan | Highlighted card, Upgrade primary button |
| Weekly usage limit | Show usage for the current period | Value and progress bar |
| Additional usage credits | Show remaining extra credit balance | Balance, Buy credits, Set auto top-up buttons |
| Monthly additional usage | Show extra usage | Numeric value |
| Monthly additional usage limit | Show limit setting | Status and Edit entry |

### Agents

| Setting | Description | Control |
| --- | --- | --- |
| Submit with ⌘ + Enter | Adjust send vs. newline shortcut | Toggle |
| Default Environment | Default environment for new agents | Dropdown |
| Default Model | Default model for new agents | Dropdown |
| New Messages | Default handling for incoming messages while working | Dropdown |
| Manually Sent Messages from Queue | Default handling when sending queued messages manually | Dropdown |
| Usage Summary | Control usage summary at the bottom of chat | Dropdown |
| Auto-Approve Mode Transitions | Control confirmation on agent mode transitions | Toggle |
| Include Third-Party Plugins, Skills, and Other Configs | Import agent configs from other tools | Toggle |
| Import Claude Code Conversations | Import and continue conversations from other tools | Toggle |
| Web Search Tool | Control agent web search capability | Toggle |
| Auto-Accept Web Search | Control search approval | Toggle |
| Web Fetch Tool | Control URL content fetching capability | Toggle |
| Wait for MCP Authentication | Control waiting for MCP authentication | Toggle |
| Sync Skills for Cloud Agents | Sync local skills to cloud agents | Toggle |
| Run Mode | Choose tool execution and approval mode | Dropdown, description, Learn more link |
| Read Access | Choose read permissions for files outside the workspace | Dropdown |
| File-Deletion Protection | Control protection against automatic file deletion | Toggle |
| External-File Protection | Control protection against writes outside the workspace | Toggle |
| Allowlist Options | Provide allowlist configuration for auto mode | Expandable control |
| Computer Use | List persistently allowed apps | App list or empty state |
| Legacy Terminal Tool | Use the legacy terminal tool for incompatible shells | Toggle |

### Remote Control

| Setting | Description | Control |
| --- | --- | --- |
| Control local agents from your phone | Access local agents on this computer from mobile | Toggle and Connected status |
| Computer name | Set the computer name shown on mobile | Text box |
| Prevent sleep | Keep the computer online while plugged in | Toggle |
| Paired devices | Show paired devices and pairing entry | Empty state, Pair a device button |
| Automatically register computers | Auto-register when signing in on other computers | Toggle |
| Disable on all of my computers | Unregister all registered computers | Unregister all button |
| Enable local self-hosted workers | Accept local execution for cloud agents | Toggle |

### Models

| Setting | Description | Control |
| --- | --- | --- |
| Explore Subagent Model | Choose model for the explore subagent | Dropdown, info icon |
| Coordinator effort | Set coordinator effort level for new Projects | Dropdown |
| Add or search model | Filter or find models to add to the picker | Search box |
| Model catalog | Control which models appear in the model picker | Per-row toggles |
| Show 35 more | Reveal remaining catalog entries | Expand button |
| API Keys | Reveal key-related configuration entries | Collapsible section |

In the collapsed state, visible models were Grok 4.7, Grok 4.6, Composer 2.5, Claude Opus 5.5, Gemini 4 Neon, Gemini 4 Carbon, Muse Wonder, GPT-5.6 Sol, Claude Fable 5.2, Claude Sonnet 5.5, Claude Opus 5, Claude Opus 4.8, and Gemini 4 Hydrogen.

### Voice

| Setting | Description | Control |
| --- | --- | --- |
| Voice chat | Show or hide the voice chat entry | Toggle |
| Agent Voice | Set voice for voice sessions | Dropdown |
| Speed | Set speech speed | Dropdown |
| Language | Set voice session language | Dropdown |
| Microphone | Choose input device | Dropdown |
| Submit Keywords | Manage dictation submit keywords | Removable tag input |
| Task Sent | Play sound when a task is sent | Toggle |
| Result Arrives | Play sound when a result arrives | Toggle |
| Needs Decision | Play sound when user decision is needed | Toggle |
| Error | Play sound on error | Toggle |

### Source Control

| Setting | Description | Control |
| --- | --- | --- |
| Review Provider | Choose PR review service | Dropdown |
| PR Link Destination | Decide where PR links open | Dropdown |
| Manage Origin Settings | Open Origin management UI | Open button |
| Commit Attribution | Add co-author attribution to agent commits | Toggle |
| PR Attribution | Add source attribution to agent-created PRs | Toggle |
| Branch Prefix | Configure branch prefix for agents | Text box |
| Max Worktrees | Control number of retained worktrees | Numeric stepper |
| Max Total Size (GB) | Control storage cap for retained worktrees | Numeric stepper |
| Cursor-Managed Worktrees | List managed worktrees | List or empty state |

### Browser & Network

| Setting | Description | Control |
| --- | --- | --- |
| Browser Automation | Choose browser automation target | Dropdown and status note |
| Browser Protection | Prevent agents from automatically using browser tools | Toggle |
| Open Local Links in Cursor Browser | Open local links in the built-in browser | Toggle |
| Open Web Links in Cursor Browser | Open web links in the built-in browser | Toggle |
| HTTP Compatibility Mode | Choose HTTP compatibility configuration | Dropdown |
| Required Domains | View or copy domains requiring connectivity | Show and Copy Domains buttons |
| Network Diagnostics | Check network connectivity to services | Run Diagnostic button |

### Code Intelligence

| Setting | Description | Control |
| --- | --- | --- |
| Cursor Tab | Use contextual code suggestions | Toggle |
| Partial Accepts | Accept suggestions word by word | Toggle, info icon |
| Suggestions While Commenting | Offer suggestions inside comments | Toggle |
| Whitespace-Only Suggestions | Offer suggestions that only modify whitespace | Toggle |
| Imports | Auto-insert TypeScript imports | Toggle |
| Ignored Files | Set file patterns excluded from suggestions | Input box with example placeholder |
| Index Repositories for Instant Grep | Locally index repositories for faster search | Toggle |
| Hierarchical .cursorignore | Apply ignore rules in subdirectories | Toggle |
| Ignore Symlinks in .cursorignore Search | Skip symlinks when searching ignored files | Toggle |
| Enable LSPs | Enable language servers in the workspace | Toggle |
| Enable LSPs for Worktrees | Enable language servers in agent worktrees | Toggle |
| Maximum Local LSP Workspaces | Limit concurrent local workspaces running LSPs | Numeric control |
| Maximum Remote LSP Workspaces | Limit concurrent remote workspaces running LSPs | Numeric control |

### Beta

| Setting | Description | Control |
| --- | --- | --- |
| Update Access | Choose update release channel | Dropdown |
| Automatic Updates | Control background automatic updates | Toggle |
| Agents Window Type | Choose Agent Window version | Dropdown |

Cloud Agents and Docs are outbound links and were inspected up to hover only. API Keys remained collapsed and no key values were read. Account areas and some workspace identifiers in screenshots are redacted.

### IDE General Exclusive Items

| Setting | Description | Control |
| --- | --- | --- |
| Editor Settings | Open editor preferences | Open button |
| Keyboard Shortcuts | Open keyboard shortcuts editor | Open button |
| Import Settings from VS Code | Import settings, extensions, and keybindings | Import button |
| Reset “Don’t Ask Again” Dialogs | View previously hidden warnings or prompts | Show button |
| Window Layout | Choose default Agent or Editor layout | Two-option segmented control with thumbnails |
| Conversation Density | Adjust detail of tool calls in chat | Dropdown |
| Title Bar | Control title bar in Agent layout | Toggle |
| Status Bar | Control window bottom status bar | Toggle |
| Review Control Location | Choose placement of inline diff review controls | Dropdown |
| Auto-Hide Editor When Empty | Expand chat area when the editor is empty | Toggle |
| Open Chat as Editor Tabs | Display chats as editor tabs | Toggle, NEW badge |

In this snapshot, IDE General omits Agent Window's Tips, Continue Interrupted Agents, and Warning Notifications.

### IDE Agents Differences

| Setting | Description | Control |
| --- | --- | --- |
| Text Size | Adjust chat text size | Dropdown |
| Code Block Word Wrap | Wrap long lines in chat code blocks | Toggle |
| Agent Autocomplete | Provide contextual suggestions while writing prompts | Toggle |
| Inline Diffs | Display diff markers inside the editor | Toggle |
| Jump to Next Diff on Accept | Jump to the next diff after accepting a change | Toggle |
| Auto Format on Agent Finish | Format files when the agent finishes | Toggle |
| Toolbar on Selection | Show add-to-chat toolbar on code selection | Toggle |
| Themed Diff Backgrounds | Show themed backgrounds in inline diffs | Toggle |
| Terminal Hint | Show worktree entry in the terminal | Toggle |

IDE Agents screenshots did not show Agent Window's Default Environment, Import Claude Code Conversations, or the Computer Use empty state.

### IDE Source Control Differences

| Setting | Description | Control |
| --- | --- | --- |
| Start Agent Review on Commit | Automatically review changes after commit | Toggle |
| Include Submodules in Agent Review | Include changes in Git submodules during review | Toggle |
| Include Untracked Files in Agent Review | Include untracked files during review | Toggle |
| Default Approach | Choose quick or more thorough review mode | Dropdown |

### Other IDE Differences

- **Code Intelligence** adds Ignore Files in .cursorignore under Codebase to specify files excluded from indexing, with an Edit button on the right. This IDE page did not show Agent Window's LSP group.
- **Browser & Network** on this IDE page did not show Agent Window's Open Web Links in Cursor Browser.
- **Plan & Usage, Models, Voice, Beta** share the same core control types across both screenshot sets.
