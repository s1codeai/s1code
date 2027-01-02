use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use anyhow::{Context, Result, ensure};
use fancy_regex::Regex;

use crate::source::{LineIndex, files, relative};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Code {
    All,
    Tests,
}

struct Home {
    name: &'static str,
    pattern: &'static str,
    scan: &'static [&'static str],
    extensions: &'static [&'static str],
    code: Code,
    homes: &'static [&'static str],
    fix: &'static str,
}

const RUST: &[&str] = &["rs"];
const TSX: &[&str] = &["ts", "tsx"];
const APP: &[&str] = &["app/src"];
const DRIVERS: &[&str] = &[
    "crates/s1-acp",
    "crates/s1-claude",
    "crates/s1-codex",
    "crates/s1-opencode",
    "crates/s1-pi",
    "crates/s1-protocol",
    "crates/s1-provider",
];

const RUST_AND_TSX: &[&str] = &["rs", "ts", "tsx"];
const PLATFORM_AND_APP: &[&str] = &["crates", "app/src"];
const PLATFORM_RUST: &[&str] = &["crates", "app/ext/s1-native/src"];

const HOMES: &[Home] = &[
    Home {
        name: "machine-search",
        pattern: r"\bfunction (?:machineKeywords|matchesMachine)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/shared/machineSearch.ts"],
        fix: "match machine names and aliases with app/src/shared/machineSearch.ts",
    },
    Home {
        name: "diff-files",
        pattern: r"\bfunction (?:DiffFileList|useDiffFiles|patchFiles|startsClosed)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/workbench/DiffFiles.tsx"],
        fix: "show file changes with DiffFileList from app/src/features/workbench/DiffFiles.tsx",
    },
    Home {
        name: "fold-mark",
        pattern: r"\bgroup(?:-hover|-focus-within)?/fold\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/FoldMark.tsx"],
        fix: "turn a row's icon into its fold arrow on hover with FoldMark, and mark the row with `foldRow`, from app/src/ui/FoldMark.tsx",
    },
    Home {
        name: "control-table",
        pattern: r"\bexport (?:const (?:control|corner|besideIcon)\b|function (?:ControlRow|FreshRow|rowSlot)\b)",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/control.ts", "app/src/ui/ControlRow.tsx"],
        fix: "take heights, corners and icon sizes from `control` and `corner` in app/src/ui/control.ts and give one row one height with ControlRow from app/src/ui/ControlRow.tsx",
    },
    Home {
        name: "sortable-list",
        pattern: r"\bfunction (?:\w*Sortable\w*|dropPlace|pendingOrder)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &[
            "app/src/ui/Sortable.tsx",
            "app/src/ui/SortableTabs.tsx",
            "app/src/lib/reorder.ts",
        ],
        fix: "let people reorder rows with Sortable from app/src/ui/Sortable.tsx and tabs with SortableTabs from app/src/ui/SortableTabs.tsx",
    },
    Home {
        name: "split-button",
        pattern: r"\bfunction \w*Split(?:Row|Button)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/SplitRow.tsx"],
        fix: "join a primary action and its menu with SplitRow from app/src/ui/SplitRow.tsx",
    },
    Home {
        name: "menu-light",
        pattern: r"\bfunction (?:levelOf|menuRow|menuLevel)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/menuLevel.ts"],
        fix: "light one menu row for the pointer and the keys with menuRow from app/src/ui/menuLevel.ts",
    },
    Home {
        name: "object-menu",
        pattern: r"\bfunction (?:CopyMenu|FileItems|FileMenu|LinkItems|LinkMenu|WebLinkItems|SubagentItems|CommitMenu|BranchItems|MachineItems|RoutineItems|ResultItems|AddItems|TextItems|NameItems|MoveMenu)\b|\bgh pr checkout\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &[
            "app/src/features/environments/MachineItems.tsx",
            "app/src/features/forge/LinkItems.tsx",
            "app/src/features/sidebar/threadItems.tsx",
            "app/src/features/thread/SubagentMenu.tsx",
            "app/src/features/thread/WebLinks.tsx",
            "app/src/features/workbench/BranchItems.tsx",
            "app/src/features/workbench/CommitMenu.tsx",
            "app/src/features/workbench/FileItems.tsx",
            "app/src/features/workbench/SelectionMenu.tsx",
            "app/src/features/workstream/RoutineItems.tsx",
            "app/src/shared/CopyMenu.tsx",
            "app/src/ui/Result.tsx",
        ],
        fix: "a thing has one list of menu rows: use the shared rows of that thing, which this rule lists as its homes (docs/FRONTEND.md#popups)",
    },
    Home {
        name: "pull-request-question",
        pattern: r#"\bt\("review\.(?:closeHint|mergeHint|mergeHintPlain)""#,
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/forge/askPullRequest.ts"],
        fix: "ask before closing or merging from a menu with app/src/features/forge/askPullRequest.ts",
    },
    Home {
        name: "pointer-corridor",
        pattern: r"\bfunction (?:within|withinCorridor|headsFor|inTriangle)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/corridor.ts"],
        fix: "keep a popup open while the pointer is on its way into it with app/src/ui/corridor.ts",
    },
    Home {
        name: "row-hold",
        pattern: r"\bfunction (?:RowHold|keepRowLit)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/RowHold.tsx"],
        fix: "keep a row lit while its menu is open with RowHold from app/src/ui/RowHold.tsx",
    },
    Home {
        name: "widest-text",
        pattern: r"\bfunction \w*Widest\b|\bmeasureText\(",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/Widest.tsx", "app/src/ui/Txt.tsx"],
        fix: "reserve the width of the longest text with Widest from app/src/ui/Widest.tsx, or `labels` and `values` on the control",
    },
    Home {
        name: "side-veil",
        pattern: r"\bfunction SideVeil\b|\bbg-linear-to-[rl] from-background",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/SideVeil.tsx"],
        fix: "fade content under a side panel with SideVeil from app/src/ui/SideVeil.tsx",
    },
    Home {
        name: "kept-page",
        pattern: r#"\bfunction KeptPages?\b|"absolute inset-0" classList=\{\{ invisible:"#,
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/KeptPages.tsx"],
        fix: "keep the pages of a tab bar open with KeptPages from app/src/ui/KeptPages.tsx, which hides them without losing their scroll position",
    },
    Home {
        name: "video",
        pattern: r"<Video\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/VideoPlayer.tsx", "app/src/ui/VideoStill.tsx"],
        fix: "play a video with VideoPlayer from app/src/ui/VideoPlayer.tsx and show its first picture with VideoStill from app/src/ui/VideoStill.tsx, which keep the place and the picture when the view comes back",
    },
    Home {
        name: "avatar",
        pattern: r"\bfunction \w*Avatar\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/Avatar.tsx"],
        fix: "show people with Avatar from app/src/ui/Avatar.tsx",
    },
    Home {
        name: "project-tracked-folder-validation",
        pattern: r"\bfn validate_tracked_folders\b",
        scan: &["crates"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-daemon/src/engine/projects.rs"],
        fix: "validate project tracked folders through the shared engine function",
    },
    Home {
        name: "workstream-folder",
        pattern: r#"join\("workstreams"\)"#,
        scan: &["crates/s1-daemon/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-daemon/src/workstream/folder.rs"],
        fix: "reach a project's files through Folder in crates/s1-daemon/src/workstream/folder.rs",
    },
    Home {
        name: "agent-page-shell",
        pattern: r"render-page\.json",
        scan: PLATFORM_AND_APP,
        extensions: RUST_AND_TSX,
        code: Code::All,
        homes: &[
            "app/src/ui/renderPage.ts",
            "crates/s1-daemon/src/workstream/page.rs",
        ],
        fix: "wrap agent-written HTML with app/src/ui/renderPage.ts, or save it with crates/s1-daemon/src/workstream/page.rs",
    },
    Home {
        name: "result-actions",
        pattern: r"\bfunction (?:ResultActions|ResultPane)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/Result.tsx"],
        fix: "use ResultActions and ResultPane in app/src/ui/Result.tsx for conversation results",
    },
    Home {
        name: "scrollbar-look",
        pattern: r"\b(?:vertical|horizontal):\s*\{\s*class:|\bScrollbar\.setTheme\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/scrollbar.ts"],
        fix: "use scrollbarTheme or pinnedScrollbar from app/src/ui/scrollbar.ts instead of a scrollbar look of your own",
    },
    Home {
        name: "latest-write",
        pattern: r"\bfunction (?:latestWrite|preferenceWrites|devicePreference)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/lib/persisted.ts"],
        fix: "use latestWrite for snapshots and devicePreference for settings from app/src/lib/persisted.ts",
    },
    Home {
        name: "progressive-resource",
        pattern: r"\bfunction progressiveResource\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/lib/snapshot.ts"],
        fix: "show partial read results with progressiveResource from app/src/lib/snapshot.ts",
    },
    Home {
        name: "shared-request",
        pattern: r"\bfunction shareInFlight\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/lib/reactive.ts"],
        fix: "share work by key with shareInFlight from app/src/lib/reactive.ts",
    },
    Home {
        name: "write-turn",
        pattern: r"\bfunction (?:inTurn|sustained)\b|\bexport const slow\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/lib/reactive.ts"],
        fix: "send changes of one object in order with inTurn and wait before showing a spinner with slow, both from app/src/lib/reactive.ts",
    },
    Home {
        name: "kept-scroll",
        pattern: r"\bcontentOffset\s*[=:]|\.setScrollOffset\(|\bviewOffset:\s*-saved\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/lib/scroll.ts"],
        fix: "return a panel to where it was left with keptScroll, keptView or keptList from app/src/lib/scroll.ts",
    },
    Home {
        name: "recent-views",
        pattern: r"\bfunction rememberRecent\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/lib/collections.ts"],
        fix: "use rememberRecent from app/src/lib/collections.ts for bounded view state",
    },
    Home {
        name: "skeleton",
        pattern: r"<View\b(?=[^<>]*\brounded-full\b)[^<>]*\bbg-surface-[23]\b[^<>]*/>|\bfunction Skeleton(?:Bar|Icon|Rows)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/Skeleton.tsx"],
        fix: "draw loading placeholders with SkeletonRows, SkeletonBar or SkeletonIcon from app/src/ui/Skeleton.tsx",
    },
    Home {
        name: "asset-url",
        pattern: r"\bClient\.(?:assetUrl|assetAction|previewKind|onAssetReset)\(",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/store/assets.ts"],
        fix: "use file subjects and capability URLs from app/src/store/assets.ts",
    },
    Home {
        name: "chat-image",
        pattern: r"\bClient\.(?:workspaceImageRead|viewedImageRead|toolOutputImageRead|attachmentImageRead|recentImage)\(",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/store/images.ts"],
        fix: "read chat images through chatImage from app/src/store/images.ts",
    },
    Home {
        name: "history-window",
        pattern: r"\bstruct (?:HistoryWindow|HistoryTurns)\b",
        scan: PLATFORM_RUST,
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-protocol/src/ops.rs"],
        fix: "use HistoryWindow from s1_protocol::ops for both cached and remote pages",
    },
    Home {
        name: "claude-session-files",
        pattern: r"\bfn (?:config_dir|session_file)\b",
        scan: &["crates/s1-claude/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-claude/src/tasks.rs"],
        fix: "resolve Claude config and session files through crate::tasks",
    },
    Home {
        name: "native-child",
        pattern: r"\bfn native_child\b|(?i:\bINSERT INTO native_children\b)",
        scan: &["crates/s1-daemon/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-daemon/src/store/threads.rs"],
        fix: "use Store::native_child to bind a provider launch to its child thread",
    },
    Home {
        name: "timeline-reader",
        pattern: r"\b(?:struct TimelineReader|fn read_timeline)\b",
        scan: &["crates/s1-daemon/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-daemon/src/store/readers.rs"],
        fix: "use Store::read_timeline for a consistent read of a chat page",
    },
    Home {
        name: "command-preview",
        pattern: r"\bfn compact_command\b",
        scan: PLATFORM_RUST,
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-protocol/src/item.rs"],
        fix: "use Item::compact_command for the wire preview of command output",
    },
    Home {
        name: "conditional-reads",
        pattern: r"\bstruct Conditional\b|\bpub if_none_match\s*:",
        scan: PLATFORM_RUST,
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-protocol/src/conditional.rs"],
        fix: "use the typed validators in s1_protocol::conditional and reads::checked",
    },
    Home {
        name: "read-cache",
        pattern: r"\bstruct ReadCache\b",
        scan: PLATFORM_RUST,
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-client-core/src/read_cache.rs"],
        fix: "use s1_client_core::read_cache::ReadCache for retained read results",
    },
    Home {
        name: "split-messages",
        pattern: r"\bDeflate(?:En|De)coder\b",
        scan: PLATFORM_RUST,
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-transport/src/parts.rs"],
        fix: "use s1_transport::Packed for large messages or s1_transport::deflate for raw DEFLATE streams",
    },
    Home {
        name: "socket-upgrade",
        pattern: r"\b(?:derive_accept_key|generate_key)\b",
        scan: PLATFORM_RUST,
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-transport/src/websocket.rs"],
        fix: "offer and check a WebSocket upgrade with s1_transport::websocket::Upgrade",
    },
    Home {
        name: "client-replies",
        pattern: r"\bwriter\s*\.send_(?:json|bytes|packed|part)\(",
        scan: &["crates/s1-daemon/src/rpc"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-daemon/src/rpc/outbox.rs"],
        fix: "hand the message to rpc::outbox, which keeps short replies ahead of large ones",
    },
    Home {
        name: "bridge-clock",
        pattern: r"\b(?:time|Instant)::now\(\)",
        scan: &["app/ext/s1-native/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["app/ext/s1-native/src/clock.rs"],
        fix: "measure elapsed time with crate::clock::elapsed",
    },
    Home {
        name: "background-work",
        pattern: r"\bOwner::detached\(\)",
        scan: &["app/ext/s1-native/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["app/ext/s1-native/src/background.rs"],
        fix: "start work that must outlive a page with crate::background::run",
    },
    Home {
        name: "snapshot-resource",
        pattern: r"\bfunction snapshotResource\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/lib/snapshot.ts"],
        fix: "use snapshotResource from app/src/lib/snapshot.ts",
    },
    Home {
        name: "scroll-edges",
        pattern: r"\bfunction scrollEdges\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/scrollEdges.ts"],
        fix: "measure a scroll view and fade its ends with scrollEdges from app/src/ui/scrollEdges.ts (a Scroll takes fadingEdgeLength={edges.fade()})",
    },
    Home {
        name: "scrolling-label",
        pattern: r"\bfunction ScrollingLabel\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/ListItem.tsx"],
        fix: "use ListItem's scrollLabel for an overflowing row title",
    },
    Home {
        name: "image-preview",
        pattern: r#"t\("attachment\.preview""#,
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/ImagePreview.tsx"],
        fix: "open images through ImagePreview from ui/ImagePreview",
    },
    Home {
        name: "render-frame",
        pattern: r"<WebView\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &[
            "app/src/ui/RenderFrame.tsx",
            "app/src/features/workbench/browser/Page.tsx",
        ],
        fix: "use RenderFrame for isolated content or the native workbench Page for browsing",
    },
    Home {
        name: "review-guide-writer",
        pattern: r"\bfunction (?:useGuideWriter|guideKey)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/forge/guide/writer.ts"],
        fix: "use the shared PR guide writer and identity in features/forge/guide/writer.ts",
    },
    Home {
        name: "timestamp-parser",
        pattern: r"\bfn parse_timestamp\(",
        scan: PLATFORM_RUST,
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-protocol/src/model.rs"],
        fix: "use s1_protocol::model::parse_timestamp for RFC 3339 timestamps",
    },
    Home {
        name: "composer-model-picker",
        pattern: r"\b(?:const (?:createPickerPanel|MainPickerPanel)|function ModelPicker)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/composer/ModelPicker.tsx"],
        fix: "use the model picker and panel state from features/composer/ModelPicker.tsx",
    },
    Home {
        name: "workbench-opening",
        pattern: r"\bfunction\s+(?:startWorkbenchPane|replacePane)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/shared/panes.ts"],
        fix: "open and resolve workbench tabs through shared/panes",
    },
    Home {
        name: "outside-press",
        pattern: r"\b(?:onPressOutside|closeOnPressOutside|closeOnBackdropPress)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &[
            "app/src/features/workbench/DetailsCard.tsx",
            "app/src/ui/Dialog.tsx",
            "app/src/ui/Popover.tsx",
            "app/src/ui/Sheet.tsx",
        ],
        fix: "follow docs/FRONTEND.md#closing: Popover and Menu close on an outside press, Dialog takes `sticky`, and panels stay until their own control closes them",
    },
    Home {
        name: "thread-tools",
        pattern: r"\bfunction\s+(?:expandSummary|toggleThreadWorkbench|toggleDetails|expandTools|collapseTools)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/workbench/tools.ts"],
        fix: "use the thread tool navigation helpers from workbench/tools",
    },
    Home {
        name: "context-ring",
        pattern: r"\bfunction\s+(?:UsageRing|GaugeArc|MeterGlyph)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/ContextBar.tsx"],
        fix: "use MeterGlyph or GaugeArc from ui/ContextBar",
    },
    Home {
        name: "shortcut-modifier",
        pattern: r"\b(?:const ShortcutModifier|function trackShortcutModifier)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/keys.ts"],
        fix: "use ShortcutModifier and trackShortcutModifier from app/src/ui/keys.ts",
    },
    Home {
        name: "keyboard-list-navigation",
        pattern: r"\bfunction (?:revealAndFocus|moveInList)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/lib/input.ts"],
        fix: "use the shared list navigation in app/src/lib/input.ts",
    },
    Home {
        name: "available-checkout",
        pattern: r"\bfunction availableCheckout\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/workbench/git.ts"],
        fix: "use availableCheckout from workbench/git to resolve an active checkout",
    },
    Home {
        name: "model-effort-metadata",
        pattern: r"\bfn add_effort\b|\.effort_(?:names|descriptions)\s*\.insert\(",
        scan: DRIVERS,
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-protocol/src/model.rs"],
        fix: "register reported effort levels with ModelInfo::add_effort",
    },
    Home {
        name: "pull-request-write-reservation",
        pattern: r#""pull_request/\{"#,
        scan: &["crates/s1-daemon/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-daemon/src/pull_requests.rs"],
        fix: "serialize writes with Engine::reserve_pull_request",
    },
    Home {
        name: "pull-request-grouping",
        pattern: r"\bfn (?:pull_request_group|blocked_on_author)\b",
        scan: &["crates", "app/ext/s1-native/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-client-core/src/forge_list.rs"],
        fix: "group and sort review rows in client-core forge_list",
    },
    Home {
        name: "pull-request-readiness",
        pattern: r"\bfn (?:panel_reasons|snapshot_focus)\b",
        scan: &["crates", "app/ext/s1-native/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-client-core/src/pull_requests/policy.rs"],
        fix: "derive PR blockers and merge readiness from client-core pull_requests",
    },
    Home {
        name: "pull-request-focus",
        pattern: r"\bfunction (?:pullRequestFocus|openPullRequestAt|canMerge)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/workbench/pullRequestStatus.ts"],
        fix: "use the PR focus and navigation helpers from workbench/pullRequestStatus.ts",
    },
    Home {
        name: "pull-request-cleanup",
        pattern: r#"\baction: "deleteBranch""#,
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/workbench/pullCleanup.ts"],
        fix: "delete a merged branch and its worktree with createPullCleanup from workbench/pullCleanup.ts",
    },
    Home {
        name: "action-drawer",
        pattern: r"\bfunction (?:ActionDrawer|DrawerButton)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/ActionDrawer.tsx"],
        fix: "put the next action under its row with ActionDrawer from ui/ActionDrawer",
    },
    Home {
        name: "host-load",
        pattern: r"\bClient\.hostLoad\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/store/hostLoad.ts"],
        fix: "read a machine's CPU, memory and storage with hostLoad from store/hostLoad.ts",
    },
    Home {
        name: "pull-request-watch-task",
        pattern: r#"format!\(\s*"pull-request-watch:"#,
        scan: &["crates", "app/ext/s1-native/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-protocol/src/pull_request.rs"],
        fix: "derive the monitor through ThreadPullRequestLink::watch_task",
    },
    Home {
        name: "canonical-path",
        pattern: r#"\.\s*canonicalize\s*\(|\b(?:fs|dunce)::(?:canonicalize|simplified|realpath)\b|\bfn\s+strip_verbatim\w*\b"#,
        scan: PLATFORM_RUST,
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-protocol/src/platform.rs"],
        fix: "use s1_protocol::platform::canonicalize or s1_provider::canonicalize_async",
    },
    Home {
        name: "windows-user-profile",
        pattern: r#"\b(?:var(?:_os)?|get)\s*\(\s*"(?i:USERPROFILE)"|\bwindows_env\s*\([^,]*,\s*"(?i:USERPROFILE)""#,
        scan: PLATFORM_RUST,
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-provider/src/shell_env.rs"],
        fix: "use std::env::home_dir for the process or s1_provider::shell_env::home_from_env for injected environments",
    },
    Home {
        name: "windows-process-flags",
        pattern: r"(?i)\b(?:const\s+(?:CREATE_NO_WINDOW|CREATE_NEW_PROCESS_GROUP)|0x0*800_?0000|0x0*000_?0200)\b",
        scan: PLATFORM_RUST,
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-protocol/src/platform.rs"],
        fix: "use the Windows process flags in s1_protocol::platform",
    },
    Home {
        name: "daemon-ownership-locks",
        pattern: r#""(?:daemon|(?:run/)?serve|service-launcher|client-launch)\.lock""#,
        scan: PLATFORM_RUST,
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-protocol/src/platform.rs"],
        fix: "use the daemon ownership lock names in s1_protocol::platform",
    },
    Home {
        name: "desktop-exit",
        pattern: r"\b(?:Application\.quit|Tray\.set)\s*\(",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/shell/lifecycle.ts"],
        fix: "use the desktop lifecycle actions in features/shell/lifecycle",
    },
    Home {
        name: "windows-taskkill",
        pattern: r#""(?i:taskkill(?:\.exe)?)"|\bfn\s+taskkill\s*\("#,
        scan: PLATFORM_RUST,
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-provider/src/process.rs"],
        fix: "use s1_provider::process::taskkill to launch the System32 executable",
    },
    Home {
        name: "windows-executable-extensions",
        pattern: r#"\b(?:var(?:_os)?|get)\s*\(\s*"(?i:PATHEXT)"|\bwindows_env\s*\([^,]*,\s*"(?i:PATHEXT)""#,
        scan: PLATFORM_RUST,
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-provider/src/shell_env.rs"],
        fix: "use the Windows executable resolver in s1_provider::shell_env",
    },
    Home {
        name: "project-grouping",
        pattern: r"\bfn build_project_groups\b",
        scan: &["crates", "app/ext/s1-native/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-client-core/src/project_grouping.rs"],
        fix: "use the shared repository grouping in client-core",
    },
    Home {
        name: "popover-content",
        pattern: r"\bInPopover\.Provider\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/Popover.tsx"],
        fix: "use the shared Popover so a nested menu stays above its parent on macOS",
    },
    Home {
        name: "compact-command",
        pattern: r#"[=!]==? ?["'`]/compact["'`]"#,
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/workbench/compact.ts"],
        fix: "tell a compact command apart with isCompactCommand from app/src/features/workbench/compact.ts",
    },
    Home {
        name: "press-feedback",
        pattern: r"(?<![\w:-])active:[\w\[(-]",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/styles.ts", "app/src/ui/scrollbar.ts"],
        fix: "a press scales the control with pressScale from app/src/ui/styles.ts (sheetPress on touch sheets); never tint or fade on press (docs/FRONTEND.md#press-and-pointer)",
    },
    Home {
        name: "link-cursor",
        pattern: r"(?<![\w-])cursor-pointer\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/styles.ts"],
        fix: "controls keep the arrow; only links that open a URL or a reference take linkCursor from app/src/ui/styles.ts (docs/FRONTEND.md#press-and-pointer)",
    },
    Home {
        name: "link-cursor-use",
        pattern: r"\blinkCursor\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &[
            "app/src/ui/styles.ts",
            "app/src/ui/Pressable.tsx",
            "app/src/ui/Mention.tsx",
            "app/src/features/thread/WebLinks.tsx",
        ],
        fix: "the hand belongs to links only: use Mention, WebLinks, Pressable shape=\"reference\" or Pressable opensUrl instead of putting linkCursor on a control (docs/FRONTEND.md#press-and-pointer)",
    },
    Home {
        name: "popup-trigger-press",
        pattern: r"<(?:Popover|Menu)\b(?:(?!<[A-Z])[\s\S])*?trigger=\{\s*(?:\([^)]*\)\s*=>\s*)?<(?:IconButton|Button)\b(?![^>]*\bopensPopup\b)",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &[],
        fix: "a button that opens a menu or popover does not scale on press: pass opensPopup (docs/FRONTEND.md#press-and-pointer)",
    },
    Home {
        name: "popup-width",
        pattern: r"\bhoverWidth\(|<(?:Popover|InteractiveHoverCard)\b(?:(?!</(?:Popover|InteractiveHoverCard)>)[\s\S])*?(?:(?<![\w-])w-\[\d{3}px\]|\bwidth:\s*(?:Math\.min\(\s*)?\d{3}\b)",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/"],
        fix: "popup panels take a width tier: pass size=\"small\" | \"medium\" | \"large\" to Popover, InteractiveHoverCard, HintPanel or HoverCard (panelWidths in app/src/ui/layout.ts); menus fit their content (docs/FRONTEND.md#popups)",
    },
    Home {
        name: "setting-cell",
        pattern: r"\bmx-3\b[^\x22\x60\n]*\bborder-t border-line-1\b|\bborder-t border-line-1\b[^\x22\x60\n]*\bmx-3\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/styles.ts"],
        fix: "rows in a settings card take their separator and inset from settingCell, so the line is as wide as the hover fill (docs/FRONTEND.md#settings)",
    },
    Home {
        name: "setting-rows",
        pattern: r"\bborder-t border-line-1\b|(?<=[\x22\x60 ])-mt-px\b",
        scan: &["app/src/features/settings", "app/src/features/environments"],
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/Setting.tsx"],
        fix: "settings lists share one separator: give each row settingCell and wrap the list in SettingRows or SettingCard, which hide the line above the first row (docs/FRONTEND.md#settings)",
    },
    Home {
        name: "capsule-controls",
        pattern: r"\bCapsuleControls\.Provider\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &[
            "app/src/features/composer/ComposerBar.tsx",
            "app/src/features/newthread/NewThread.tsx",
        ],
        fix: "capsule controls belong to the composer zone only; elsewhere controls take their radius from their height (docs/FRONTEND.md#controls)",
    },
    Home {
        name: "connect-host-subscription",
        pattern: r"\b(?:Client\.waitConnectHost|function watchConnectHosts)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/store/connect.ts"],
        fix: "read connectHosts from store/connect so the settings page and approval banner share one subscription",
    },
    Home {
        name: "machine-name",
        pattern: r"\bexport (?:function|const) (?:machineName|environmentName)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/shared/names.ts"],
        fix: "use machineName in access settings and environmentName for the general host label",
    },
    Home {
        name: "peer-lists",
        pattern: r"\bfunction (?:usePeerLists|canLinkFrom|peerHealth)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/environments/map/peerLines.ts"],
        fix: "share the peer directory, its permissions and its health checks across the map and list",
    },
    Home {
        name: "peer-paths",
        pattern: r"\bfunction (?:PeerPaths|AccessMeter|TwoWayArrows)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/environments/map/PeerPaths.tsx"],
        fix: "reuse the link arrows and access meter in map/PeerPaths",
    },
    Home {
        name: "peer-access",
        pattern: r"\b(?:function (?:UnlinkButton|peerDescription|peerStatus)|export const (?:accessLabels|accessHint|peerAction))\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/environments/LinkedMachines.tsx"],
        fix: "share grant descriptions and revocation controls with LinkedMachines",
    },
    Home {
        name: "project-machines",
        pattern: r"\bfunction (?:DraftMachines|checkoutTargets|addCheckout)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/newthread/ProjectMachines.tsx"],
        fix: "the project menu of a draft is the one place that picks a machine; start chats with newChat elsewhere",
    },
    Home {
        name: "peer-address-policy",
        pattern: r"\bfn (?:add_peer_origin|peer_origin|plain_lan)\b",
        scan: PLATFORM_RUST,
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-client-core/src/net/remote.rs"],
        fix: "use net::remote to validate and select machine link addresses",
    },
    Home {
        name: "granted-scopes",
        pattern: r"\bfunction (?:GrantedScopes|PermissionPicker|pairingPermissions)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/environments/PairingPermissions.tsx"],
        fix: "reuse PairingPermissions to select and display groups of permissions",
    },
    Home {
        name: "connection-permissions",
        pattern: r"\b(?:function ConnectionPermissions|const accessNames)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/environments/Permissions.tsx"],
        fix: "reuse ConnectionPermissions and accessNames for the active connection",
    },
    Home {
        name: "session-permission-check",
        pattern: r"\b(?:function|const) hasPermission\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/store/session.ts"],
        fix: "use hasPermission from store/session for local and remote actions",
    },
    Home {
        name: "settings-scope",
        pattern: r"\b(?:function SettingsScope|(?:const|function) setSettingsTarget)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &[
            "app/src/features/settings/SettingsScope.tsx",
            "app/src/features/environments/target.ts",
        ],
        fix: "put `<SettingsScope />` in the `trailing` of the page header, or of the one group it applies to",
    },
    Home {
        name: "settings-subpage-header",
        pattern: r"\bfunction SubpageHeader\b|\bsettings-subpage-back\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/settings/SubpageHeader.tsx"],
        fix: "open rare settings on a subpage with SubpageHeader from app/src/features/settings/SubpageHeader.tsx",
    },
    Home {
        name: "agent-setup",
        pattern: r"\bawait startProvider(?:Auth|Install)\(|\bconst installGuides\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/settings/providers/Setup.tsx"],
        fix: "install and sign in with agentSetup from app/src/features/settings/providers/Setup.tsx",
    },
    Home {
        name: "daemon-runtime-artifact-lock",
        pattern: r#""runtime-artifacts\.lock""#,
        scan: &["crates/s1-daemon/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-daemon/src/service/update/state.rs"],
        fix: "coordinate daemon runtime staging and pruning through artifact_lock",
    },
    Home {
        name: "remote-maintenance-wire",
        pattern: r#""x-s1-maintenance"|\bstruct UpgradeQuery\b"#,
        scan: &["crates", "app/ext/s1-native/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-protocol/src/remote.rs"],
        fix: "use the frozen maintenance header and query from s1-protocol",
    },
    Home {
        name: "fleet-update-reconnect",
        pattern: r"\bfn wait_for_restart\(",
        scan: &["crates/s1-client-core/src", "app/ext/s1-native/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-client-core/src/updates/run.rs"],
        fix: "use the shared fleet update outcome check in client-core",
    },
    Home {
        name: "desktop-update-reconnect",
        pattern: r"\bfn wait_for_desktop_update\(",
        scan: &["crates/s1-client-core/src", "app/ext/s1-native/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-client-core/src/updates/desktop.rs"],
        fix: "use the desktop update token and reconnect checks from client-core",
    },
    Home {
        name: "usage-merge",
        pattern: r"\bfn merge_usage\s*(?:<|\()",
        scan: &["crates", "app/ext/s1-native/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-client-core/src/usage.rs"],
        fix: "merge usage across machines in s1-client-core",
    },
    Home {
        name: "update-submission",
        pattern: r"\b(?:start|install|retry)Updates\s*\(",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/updates/actions.ts"],
        fix: "use updateAction or requestUpdates to validate update targets and confirm interruptions before activation",
    },
    Home {
        name: "app-updater-bridge",
        pattern: r#"from\s+["']nsh/updater["']"#,
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/store/appUpdater.ts"],
        fix: "route nsh/updater calls through app/src/store/appUpdater.ts",
    },
    Home {
        name: "connection-event-context",
        pattern: r"\bpub fn (?:web_(?:opened|received|closed)|wake_connections|set_network_available)\s*\((?![^{]*\bModuleCx\b)",
        scan: &["app/ext/s1-native/src/client.rs"],
        extensions: RUST,
        code: Code::All,
        homes: &[],
        fix: "take &mut ModuleCx so connection events run in order inside the reactive graph",
    },
    Home {
        name: "connect-host-request-code",
        pattern: r"s1-host-request-code-v1",
        scan: &["crates", "app/ext/s1-native/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-protocol/src/connect/host_request.rs"],
        fix: "derive host verification codes through the shared protocol function",
    },
    Home {
        name: "connect-browser-authorization",
        pattern: r#""(?:code_verifier|code_challenge_method)""#,
        scan: &[
            "crates/s1-client-core/src",
            "crates/s1-daemon/src/cli",
            "app/ext/s1-native/src",
        ],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-client-core/src/net/remote/account.rs"],
        fix: "use the shared browser sign-in attempt in client-core",
    },
    Home {
        name: "provider-install-command",
        pattern: r"curl -fsSL https://(?:claude\.ai|chatgpt\.com/codex|antigravity\.google/cli)/install\.sh",
        scan: &["crates", "app/src", "app/ext/s1-native/src"],
        extensions: &["rs", "tsx", "ts"],
        code: Code::All,
        homes: &[
            "crates/s1-claude/src/setup.rs",
            "crates/s1-codex/src/setup.rs",
            "crates/s1-acp/src/agy/setup.rs",
        ],
        fix: "use the vendor installer supplied by the provider setup service",
    },
    Home {
        name: "local-daemon-stop",
        pattern: r"\b(?:request|call|new)::<DaemonStop>",
        scan: &["crates/s1-client-core/src", "app/ext/s1-native/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-client-core/src/net/session.rs"],
        fix: "use stop_local_daemon to stop the local daemon without launching a new one",
    },
    Home {
        name: "connect-connector-process",
        pattern: r#""TUNNEL_TOKEN""#,
        scan: &["crates"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-daemon/src/process.rs"],
        fix: "start the managed tunnel through the connector process helper",
    },
    Home {
        name: "daemon-network-access-preference",
        pattern: r#""network-access\.json""#,
        scan: &["crates/s1-daemon/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-daemon/src/remote/network_access.rs"],
        fix: "use the daemon network access preference to resolve and persist the listener setting",
    },
    Home {
        name: "connect-built-in-config",
        pattern: r"relay(?:-dev-owner)?\.s1code\.dev|\.clerk\.accounts\.dev",
        scan: &["crates", "app/src", "app/ext/s1-native/src"],
        extensions: &["rs", "ts", "tsx"],
        code: Code::All,
        homes: &["crates/s1-protocol/src/connect.rs"],
        fix: "read the built-in S1 Connect relay and Clerk instance from s1_protocol::connect",
    },
    Home {
        name: "connect-pairing-alphabet",
        pattern: r"23456789ABCDEFGHJKLMNPQRSTUVWXYZ",
        scan: &["crates", "app/ext/s1-native/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-protocol/src/connect.rs"],
        fix: "derive pairing and verification codes using the protocol alphabet",
    },
    Home {
        name: "pairing-invite",
        pattern: r"\bfunction (?:EndpointShare|OtherEndpoints|linkClock|followInvite)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/environments/PairingInvite.tsx"],
        fix: "share invitation rendering, expiration and consumption tracking through PairingInvite.tsx",
    },
    Home {
        name: "computer-invite",
        pattern: r"\b(?:inviteComputer|waitForComputer)\(",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &[
            "app/src/features/environments/add/computerLink.ts",
            "app/src/store/environments.ts",
        ],
        fix: "invite another computer through issueComputerLink in add/computerLink.ts",
    },
    Home {
        name: "connect-link-switch",
        pattern: r"\b(?:un)?linkConnectHost\(",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &[
            "app/src/features/environments/connectHost.ts",
            "app/src/store/connect.ts",
        ],
        fix: "turn S1 Connect on or off for a machine through linkSwitch in connectHost.ts",
    },
    Home {
        name: "title-bar-area",
        pattern: r"\btitleBar\(\)",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/layout.ts", "app/src/ui/TitleBar.tsx"],
        fix: "keep popups out of the hidden title bar strip with popupMargin() from app/src/ui/layout.ts (macOS gives presses there to window dragging), and draw title bars with app/src/ui/TitleBar.tsx, which clears the window controls",
    },
    Home {
        name: "browser-remote-storage",
        pattern: r"\b(?:indexedDB\.open|crypto\.subtle\.(?:sign|generateKey))\s*\(",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/store/browserHost.ts"],
        fix: "perform browser key operations and catalog transactions through the remote host adapter",
    },
    Home {
        name: "direct-proof-claims",
        pattern: r"\bProofClaims\s*\{",
        scan: &["crates/s1-client-core/src", "app/ext/s1-native/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-client-core/src/net/remote/proof.rs"],
        fix: "construct DPoP claims in the client-core proof signer",
    },
    Home {
        name: "remote-session-endpoints",
        pattern: r#""(?:/api/auth/websocket-ticket/rpc|/\.well-known/s1/environment|/oauth/token)""#,
        scan: &[
            "crates/s1-protocol/src",
            "crates/s1-daemon/src/remote",
            "crates/s1-client-core/src/net",
            "app/ext/s1-native/src",
        ],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-protocol/src/remote.rs"],
        fix: "share the remote session endpoint constants in s1_protocol::remote",
    },
    Home {
        name: "middle-text",
        pattern: r"\bfunction\s+MiddleTxt\b|ellipsis-middle",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/Txt.tsx"],
        fix: "use the middle prop on Txt from `app/src/ui/Txt.tsx`",
    },
    Home {
        name: "diff-colors",
        pattern: r"\bconst\s+diffColors\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/PatchView.tsx"],
        fix: "use diffColors from `app/src/ui/PatchView.tsx`",
    },
    Home {
        name: "git-fetch-remote-urls",
        pattern: r#"\.\s*(?:strip_suffix|r?split_once)\s*\(\s*" \(fetch\)""#,
        scan: &["crates/s1-daemon/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-daemon/src/git/repository_identity.rs"],
        fix: "parse git remote -v with repository_identity::fetch_remote_urls so partial clone filters are accepted",
    },
    Home {
        name: "git-process",
        pattern: r#"\bCommand\s*::\s*new\s*\(\s*"(?:git|gh)"\s*\)"#,
        scan: &["crates/s1-daemon/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-daemon/src/git/process.rs"],
        fix: "start git or gh through `crate::git::process::GitCommand`",
    },
    Home {
        name: "outbound-http",
        pattern: r"\bClient\s*::\s*builder\s*\(|\.\s*send\s*\(\s*\)",
        scan: &["crates/s1-daemon/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-daemon/src/http.rs"],
        fix: "build clients and send HTTP requests through `crate::http`",
    },
    Home {
        name: "tailscale-command",
        pattern: r#"const\s+[A-Z_]+\s*:\s*&str\s*=\s*"tailscale"|(?:Command|Path)\s*::\s*new\s*\(\s*"tailscale""#,
        scan: &["crates/s1-daemon/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-daemon/src/process.rs"],
        fix: "invoke Tailscale through the bounded crate::process gateway",
    },
    Home {
        name: "system-command",
        pattern: r#""(?:[^"\s]*/)?(?:busctl|hostnamectl|loginctl|launchctl|scutil|systemctl)""#,
        scan: &["crates/s1-daemon/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-daemon/src/process.rs"],
        fix: "invoke system commands through the bounded crate::process gateway",
    },
    Home {
        name: "path-search",
        pattern: r"\benv::(split_paths|join_paths)\b",
        scan: &["crates/s1-daemon/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-daemon/src/agent/path.rs"],
        fix: "search PATH with `crate::agent::path::find_executable` and extend it with `prepend_path`",
    },
    Home {
        name: "project-settings-overrides",
        pattern: r"\.project_settings_overrides\s*\.\s*(?:entry|insert|remove)\s*\(",
        scan: &["crates/s1-daemon/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-daemon/src/settings.rs"],
        fix: "apply project settings through `settings.update` so inherited fields are preserved",
    },
    Home {
        name: "release-version",
        pattern: r#""S1_DAEMON_VERSION""#,
        scan: &["crates", "app/ext/s1-native/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-protocol/src/update.rs"],
        fix: "get the compiled release version from s1_protocol::update::VERSION",
    },
    Home {
        name: "daemon-database-path",
        pattern: r#"\.\s*join\(\s*"s1code\.db"\s*\)"#,
        scan: &["crates/s1-daemon/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-daemon/src/store.rs"],
        fix: "use Store::path to locate the daemon database",
    },
    Home {
        name: "atomic-write",
        pattern: r"\bNamedTempFile::new_in\b",
        scan: &["crates/s1-daemon/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-daemon/src/atomic_file.rs"],
        fix: "replace the file with `crate::atomic_file::write_atomic`",
    },
    Home {
        name: "client-change-ids",
        pattern: r"\bfn (?:push_unique|merge_unique)<",
        scan: &["crates/s1-client-core/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-client-core/src/change.rs"],
        fix: "merge changed IDs with the shared helpers in change.rs",
    },
    Home {
        name: "scoped-thread-queries",
        pattern: r"\bfn (?:project_threads|listed_threads|side_chats)\(",
        scan: &["crates/s1-daemon/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-daemon/src/store/threads.rs"],
        fix: "select the relevant thread summaries in store/threads.rs",
    },
    Home {
        name: "page-turns",
        pattern: r"\bfn\s+page_turns\b|\.turns_for\(",
        scan: &["crates/s1-daemon/src/rpc"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-daemon/src/rpc/server.rs"],
        fix: "read item pages with their turn summaries and propagate query failures through page_turns",
    },
    Home {
        name: "turn-query-errors",
        pattern: r"\.(?:turns_for|history|snapshot)\([^;]*?\)\s*\.unwrap_or_default\(",
        scan: &["crates/s1-daemon/src/rpc"],
        extensions: RUST,
        code: Code::All,
        homes: &[],
        fix: "return the read error instead of sending an incomplete item page",
    },
    Home {
        name: "thread-item-queries",
        pattern: r"\bfn (?:message_items|item_count|question_items|has_pending_question|timeline_page|has_user_message|visit_side_chat_messages|latest_agent_message|latest_delegation|attachment_items)\(|\.timeline\([^)]*\)\?\s*\.len\(\)",
        scan: &["crates/s1-daemon/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-daemon/src/store/events.rs"],
        fix: "use the focused timeline queries in store/events.rs to avoid decoding the full history",
    },
    Home {
        name: "thread-upserted",
        pattern: r"\bEnvEvent::ThreadUpserted\s*\{\s*thread\b",
        scan: &["crates/s1-daemon/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-daemon/src/rpc/hub.rs"],
        fix: "publish the thread with `Hub::thread_upserted(&thread)`",
    },
    Home {
        name: "worktree-list",
        pattern: r#""worktree",\s*"list""#,
        scan: &["crates/s1-daemon/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-daemon/src/worktree/registration.rs"],
        fix: "read registered worktrees with `crate::worktree::registration::registered`",
    },
    Home {
        name: "text-request",
        pattern: r"\bTextRequest\s*\{",
        scan: &["crates/s1-daemon/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-daemon/src/git/text_generation.rs"],
        fix: "generate text through `crate::git::text_generation::TextGenerator`",
    },
    Home {
        name: "live-background-driver-fixture",
        pattern: r#""(?:S1_LIVE_MODEL|job\.sock)""#,
        scan: DRIVERS,
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-provider/src/testing/live.rs"],
        fix: "use s1_provider::testing::live for live CLI setup and the background job lifeline",
    },
    Home {
        name: "system-hostname",
        pattern: r"\bgethostname\s*\(",
        scan: &["crates/s1-daemon/src"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-daemon/src/environment_label.rs"],
        fix: "use environment_label::system_hostname for portable hostname lookup",
    },
    Home {
        name: "draft-store",
        pattern: r"\bstruct\s+DraftStore\b",
        scan: PLATFORM_RUST,
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-client-core/src/draft.rs"],
        fix: "restore and edit composer drafts through s1_client_core::draft::DraftStore",
    },
    Home {
        name: "json-decode",
        pattern: r"\bserde_json::from_(?:str|slice)(?:::[^(\n]+)?\([^();]*\)\s*\.unwrap_or_default\(",
        scan: PLATFORM_RUST,
        extensions: RUST,
        code: Code::All,
        homes: &[],
        fix: "propagate the decode error and preserve the saved value instead of replacing it with an empty default",
    },
    Home {
        name: "storage-errors",
        pattern: r"\bvoid\s+writeStored\(|\b(?:writeStored|Storage\.(?:setItem|removeItem))\([^;\n]+?\)\s*\.catch\(\s*\(\)\s*=>\s*\{\s*\}\s*\)",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &[],
        fix: "return or await the storage write, or report the failure with its storage key",
    },
    Home {
        name: "web-seeded-thread",
        pattern: r"Fix the workspace sidebar hover and context menu|\bfunction\s+(?:openSeededThread|selectSeededThread)\b",
        scan: &["tests/web"],
        extensions: TSX,
        code: Code::All,
        homes: &["tests/web/checkout.ts"],
        fix: "use seededThread, openSeededThread or selectSeededThread from ./checkout",
    },
    Home {
        name: "web-overlay-history",
        pattern: r"\bfunction\s+clickAndWaitForHistory\b",
        scan: &["tests/web"],
        extensions: TSX,
        code: Code::All,
        homes: &["tests/web/scenarios.ts"],
        fix: "use clickAndWaitForHistory from ./scenarios when dismissing an overlay before reload",
    },
    Home {
        name: "web-transcript",
        pattern: r"\bfunction\s+(?:topmostWorked|openSegments)\b",
        scan: &["tests/web"],
        extensions: TSX,
        code: Code::All,
        homes: &["tests/web/scenarios.ts"],
        fix: "reuse the transcript locators from ./scenarios",
    },
    Home {
        name: "web-turn-order",
        pattern: r#"\b(?:getByTestId|id)\(\s*["']worked["']\s*\)\s*\.\s*(?:first|last|nth)\s*\("#,
        scan: &["tests/web"],
        extensions: TSX,
        code: Code::All,
        homes: &[],
        fix: "locate the intended turn by content or use topmostWorked from ./scenarios for visual order",
    },
    Home {
        name: "web-one-shot-read",
        pattern: r"(?<!await )\bexpect\([^;\n)]*?\bawait (?!(?:[\w.!?\[\]]*\.)?(?:call|grants|run|text|path|phase|race)\()[\w.!?\[\]]+\(",
        scan: &["tests/web"],
        extensions: TSX,
        code: Code::All,
        homes: &[],
        fix: "the page may still be settling when it is read once. Use an assertion that retries: `await expect(locator)…` or `await expect.poll(() => read())…`",
    },
    Home {
        name: "web-unread-reply",
        pattern: r"(?m)^\s*(?:(?:for|if) \([^\n]*\) )?await call(?:<[^>\n]*>)?\(",
        scan: &["tests/web"],
        extensions: TSX,
        code: Code::All,
        homes: &[],
        fix: "the daemon may refuse, and what stays behind breaks a later spec. Check the reply: `expect((await call(…)).ok).toBe(true)`",
    },
    Home {
        name: "fade-mask",
        pattern: r"\bmaskImage\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &[
            "app/src/features/composer/ModelReel.tsx",
            "app/src/ui/Clamp.tsx",
            "app/src/ui/PanelTab.tsx",
            "app/src/ui/Txt.tsx",
            "app/src/ui/motion.tsx",
            "app/src/ui/scrollEdges.ts",
        ],
        fix: "fade the ends of a Scroll with `scrollEdges`, long text with `Clamp` and a label with Txt's `fade`; a mask of your own also hides the scroll bar",
    },
    Home {
        name: "web-test-delay",
        pattern: r"\b(?:waitForTimeout|setTimeout|setInterval)\s*\(",
        scan: &["tests/web"],
        extensions: TSX,
        code: Code::All,
        homes: &[],
        fix: "wait for the expected locator, event, or daemon state instead of a fixed delay",
    },
    Home {
        name: "visual-capture",
        pattern: r"\btry\s*\{\s*await\s+\w+\.screenshot\([^;]*\);\s*(?:return true;\s*)?\}\s*catch\b",
        scan: &["app/visual"],
        extensions: TSX,
        code: Code::All,
        homes: &[],
        fix: "await the screenshot directly so a missing capture fails the native suite",
    },
    Home {
        name: "app-test-delay",
        pattern: r"\.wait\s*\(\s*\d",
        scan: &["app"],
        extensions: TSX,
        code: Code::Tests,
        homes: &[],
        fix: "wait for the expected state with waitFor or waitUntil instead of a fixed delay",
    },
    Home {
        name: "app-ready",
        pattern: r#"\benabled\("id:nav-new"\)|\bopen\("\.{1,2}/App\.tsx"[^;]*;\s*(?:await \w+\.waitFor\("id:(?:sidebar|sidebar-updates|nav-[a-z]+)"[^;]*;\s*)?await \w+\.press\("#,
        scan: &["app"],
        extensions: TSX,
        code: Code::Tests,
        homes: &["app/LiveTestKit.ts"],
        fix: "wait with `appReady` from app/LiveTestKit.ts before the first press: the first-run layer covers the window until the daemon has answered",
    },
    Home {
        name: "test-sleep",
        pattern: r"\b(?:time|thread)::sleep\s*\(",
        scan: PLATFORM_RUST,
        extensions: RUST,
        code: Code::Tests,
        homes: &[],
        fix: "wait for the event, channel, or paused-clock advance the test depends on instead of sleeping",
    },
    Home {
        name: "test-executable-script",
        pattern: r"\bfs::write\(\s*[^;]*?#!/|\bfs::write\(\s*&?([\w.]+)\s*,[^;]*;\s*(?:#\[cfg\([^\]]*\)\]\s*)?(?:std::)?fs::set_permissions\(\s*&?\1\s*,[^;]*?from_mode\(0o[0-7]*[1357][0-7]*\)",
        scan: &["crates", "app/ext/s1-native/src"],
        extensions: RUST,
        code: Code::Tests,
        homes: &["crates/s1-provider/src/testing.rs"],
        fix: "install executable test scripts with s1_provider::testing::install_script, which writes them outside this process so parallel spawns cannot hit ETXTBSY",
    },
    Home {
        name: "mcp-tool-exposure",
        pattern: r#"(?:const|static) \w+: &str = "s1code-tool-exposure"|\benum ToolExposure\b"#,
        scan: PLATFORM_RUST,
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-provider/src/exposure.rs"],
        fix: "use s1_provider::{TOOL_EXPOSURE_HEADER, ToolExposure} for the MCP tool exposure header",
    },
    Home {
        name: "compaction-tool",
        pattern: r#""context_compaction""#,
        scan: DRIVERS,
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-protocol/src/item.rs"],
        fix: "build the row with `ItemBody::compaction()` and test it with `ItemBody::is_compaction()`",
    },
    Home {
        name: "capabilities-table",
        pattern: r"(?<!-> )(?<!impl )(?<!struct )\bCapabilities \{",
        scan: DRIVERS,
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-protocol/src/model.rs"],
        fix: "read the agent's capabilities from `Capabilities::of(kind)`",
    },
    Home {
        name: "loopback-http",
        pattern: r"\bhttp1::handshake\b",
        scan: DRIVERS,
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-provider/src/http.rs"],
        fix: "send the request with `s1_provider::http::send`",
    },
    Home {
        name: "forge-detail-layout",
        pattern: r"\bfunction (?:DetailBar|DetailScroll)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/forge/DetailLayout.tsx"],
        fix: "use the shared pull request and issue header bar and scroll layout from forge/DetailLayout",
    },
    Home {
        name: "forge-detail-card",
        pattern: r"\bfunction (?:CardPanel|CardRow|LabelsRow)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/forge/DetailCard.tsx"],
        fix: "use the shared detail card rows from forge/DetailCard",
    },
    Home {
        name: "forge-timeline",
        pattern: r"\bfunction (?:TimelineRow|EventLine|CommentBody|useActivityFilter)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/forge/Timeline.tsx"],
        fix: "use the shared activity rows, comments and filter from forge/Timeline",
    },
    Home {
        name: "forge-comment-field",
        pattern: r"\bfunction (?:CommentField)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/forge/CommentField.tsx"],
        fix: "use the shared comment box from forge/CommentField",
    },
    Home {
        name: "forge-review-fields",
        pattern: r"\bfunction (?:ReviewEdit|CandidatePicker|ReviewInput|ReviewReactions)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/forge/ReviewFields.tsx"],
        fix: "use the shared editable fields, candidate picker, and reactions from forge/ReviewFields",
    },
    Home {
        name: "browser-storage",
        pattern: r"\bStorage\.(getItem|setItem|removeItem)\(|\bfunction\s+writeStoredInBackground\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/lib/persisted.ts"],
        fix: "keep the value in a `persisted(key, initial, codec)` signal, or call `readStored` / `writeStored`",
    },
    Home {
        name: "raw-timer",
        pattern: r"\b(setTimeout|setInterval|requestAnimationFrame)\(",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/lib/timers.ts"],
        fix: "schedule with `nextFrame`, `wait`, or `pending()`, which cancel with their owner",
    },
    Home {
        name: "thread-row-motion",
        pattern: r"\bfunction threadRows\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/sidebar/SectionHeader.tsx"],
        fix: "use threadRows to animate local sidebar changes",
    },
    Home {
        name: "conversation-scroll",
        pattern: r"\bfunction (?:followsEnd|jumpToMessage|jumpToEnd|rowText)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/thread/reading.ts"],
        fix: "use the shared scrolling and recycled row helpers from thread/reading",
    },
    Home {
        name: "motion-primitives",
        pattern: r"\b(Collapsible|LayoutAnimation|ShaderEffect|animateLayout|createAnimatedValue|function (?:FoldCount|FoldEdge|FoldRow|FoldSlot|FoldSwap|FoldText|Ticker|calmUntil|createFoldList|foldList|foldSlide|revealState|settlingShift))\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/motion.tsx"],
        fix: "use `Reveal`, `FoldCount`, `FoldEdge`, `FoldRow`, `FoldSlot`, `Ticker`, `FoldSwap`, `foldSlide`, `Presence`, `Morph`, `glide`, `settlingShift`, `animatedValue` or `Shimmer` from `ui/motion` for shared motion behavior",
    },
    Home {
        name: "material-shader",
        pattern: r"\b(Shader|shadersAvailable|materialShader)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/Material.tsx", "app/src/ui/materialShader.ts"],
        fix: "draw a provider's surface with `Material` from `ui/Material`, which holds the fallback without a GPU and reduced motion",
    },
    Home {
        name: "settings-focus-index",
        pattern: r"\bfunction initialFocusIndex\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/settings/navigation.ts"],
        fix: "resolve the requested settings row with initialFocusIndex from settings/navigation",
    },
    Home {
        name: "thread-families",
        pattern: r"\bfunction\s+threadFamilies\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/store/session.ts"],
        fix: "use threadFamilies from store/session for child threads and their progress",
    },
    Home {
        name: "horizontal-measurements",
        pattern: r"\bfunction\s+horizontalMeasurements\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/layout.ts"],
        fix: "use horizontalMeasurements from ui/layout for item positions and widths",
    },
    Home {
        name: "first-by",
        pattern: r"\bfunction\s+firstBy\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/lib/collections.ts"],
        fix: "keep the first item for each key with firstBy from lib/collections",
    },
    Home {
        name: "partition-point",
        pattern: r"\bfunction\s+partitionPoint\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/lib/collections.ts"],
        fix: "search ordered ranges with partitionPoint from lib/collections",
    },
    Home {
        name: "group-by",
        pattern: r"\bfunction groupBy\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/lib/collections.ts"],
        fix: "group items in input order with groupBy from lib/collections",
    },
    Home {
        name: "virtual-rows",
        pattern: r#"\bfunction VirtualRows\b|<List\s+[^>]*viewport="parent""#,
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/VirtualRows.tsx"],
        fix: "use VirtualRows from ui/VirtualRows for keyed rows in an enclosing scroll view",
    },
    Home {
        name: "sidebar-thread-order",
        pattern: r"\bfunction\s+(?:keepOrderWhileRenaming|sortThreads|childrenByParent)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/sidebar/view.ts"],
        fix: "order sidebar threads and preserve active renames with sidebar/view",
    },
    Home {
        name: "row-shift-guard",
        pattern: r"\bfunction\s+(pressGate|trackRow)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/sidebar/shiftGuard.ts"],
        fix: "guard presses on rows that move with `trackRow` and `pressGate` from the sidebar shift guard",
    },
    Home {
        name: "own-input",
        pattern: r"\b(?:function|const)\s+(?:noteInput|typesText)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/lib/input.ts"],
        fix: "use `typesText`, `noteInput` or `ownInput` from `lib/input` for typed text and user input",
    },
    Home {
        name: "motion-springs",
        pattern: r"ease-spring-\[",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/motion.tsx"],
        fix: "use the spring tokens `ease` and `springs` from `ui/motion`",
    },
    Home {
        name: "spinner",
        pattern: r"\banimate-spin\b|\bfunction ProgressLine\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/motion.tsx"],
        fix: "use `Spinner` or `ProgressLine` from `ui/motion` (or `Glyph kind=\"spin\"`)",
    },
    Home {
        name: "composer-notice",
        pattern: r"\bfunction\s+(Notice|NoticeSlot)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/Notice.tsx"],
        fix: "show content above the composer with `NoticeSlot` and `Notice` from `ui/Notice`",
    },
    Home {
        name: "composer-chips",
        pattern: r"\bfunction\s+(NoticeChips?|StatusChips?)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/NoticeChips.tsx"],
        fix: "show a short state above the composer with `NoticeChips` from `ui/NoticeChips`",
    },
    Home {
        name: "file-panel-state",
        pattern: r"\bfunction\s+FilePanel(?:Loading|Error)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/workbench/FileView.tsx"],
        fix: "use the workbench file panel's loading or error state",
    },
    Home {
        name: "clipboard-write",
        pattern: r"\bClipboard\.writeText\(",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/shared/feedback.ts"],
        fix: "copy with `CopyButton` / `CopyIconButton`, or `copyText` from a menu item",
    },
    Home {
        name: "no-toast",
        pattern: r#"\b(?:ToastManager|ToastStack|showToast|ToastHost)\b|\bToast\b[^\n]*\bfrom "nsh/base""#,
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &[],
        fix: "use `copyText`, `report` or `offerUndo`; app/src/ui/TopNotice.tsx draws the one notice they share",
    },
    Home {
        name: "top-notice",
        pattern: r"\bshowNotice\(",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &[
            "app/src/ui/TopNotice.tsx",
            "app/src/shared/notices.ts",
            "app/src/shared/feedback.ts",
        ],
        fix: "a notice is only for something the user just did that left no trace: use `copyText`, `report` or `offerUndo`",
    },
    Home {
        name: "failure-log",
        pattern: r"\bconsole\.error\(",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/lib/problems.ts"],
        fix: "use `logProblem` for a background failure nobody sees, or `logShownFailure` when the screen already shows it",
    },
    Home {
        name: "failure-slot",
        pattern: r"\bfunction (?:failureSlot|pressing|pressedSlot|FailureMark|ControlMark)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/failure.tsx"],
        fix: "use `failureSlot`, `pressing` and `ControlMark` from app/src/ui/failure.tsx to show the wait and the failure on the control that was pressed",
    },
    Home {
        name: "landing-sentence",
        pattern: r"\bfunction (?:Sentence|createPen|ReturnKey|LandingPage)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &[
            "app/src/ui/Sentence.tsx",
            "app/src/ui/ReturnKey.tsx",
            "app/src/ui/Landing.tsx",
        ],
        fix: "write a page as one sentence with `Sentence` and `createPen` from app/src/ui/Sentence.tsx, `ReturnKey` from app/src/ui/ReturnKey.tsx and `LandingPage` from app/src/ui/Landing.tsx",
    },
    Home {
        name: "checkout-removal",
        pattern: r"\bremoveWorktree\(",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &[
            "app/src/features/settings/worktreeProtection.ts",
            "app/src/store/worktrees.ts",
        ],
        fix: "remove a checkout with `removeCheckout` from app/src/features/settings/worktreeProtection.ts, which also names the reason a removal was refused",
    },
    Home {
        name: "review-draft-submit",
        pattern: r"\bfunction submitReviewDraft\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/forge/reviewDrafts.ts"],
        fix: "send a review with `submitReviewDraft` from app/src/features/forge/reviewDrafts.ts, which keeps comments added while it was sending",
    },
    Home {
        name: "tooltip-primitive",
        pattern: r"\b(?:Tooltip as BaseTooltip|HoverCard as BaseHoverCard|function (?:HoverCard|HintText))\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/Tip.tsx", "app/src/ui/InteractiveHoverCard.tsx"],
        fix: "use Tip or HoverCard from app/src/ui/Tip.tsx, or InteractiveHoverCard for a card the pointer and keyboard can enter",
    },
    Home {
        name: "status-line",
        pattern: r"\bfunction StatusLine\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/ui/Status.tsx"],
        fix: "render the one-line status with `StatusLine` from `app/src/ui/Status.tsx`",
    },
    Home {
        name: "status-text",
        pattern: r#"<Txt\b[^>]*\btone="destructive""#,
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &[
            "app/src/ui/",
            "app/src/features/thread/StepLine.tsx",
            "app/src/features/thread/Steps.tsx",
        ],
        fix: "show the failure with `StatusLine` and `errorStatus` in the row's status slot, a reserved line or the dialog's `status`",
    },
    Home {
        name: "transcript-command-output",
        pattern: r"\bfunction CommandOutput\b",
        scan: &["app/src/features/thread"],
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/thread/ToolDetail.tsx"],
        fix: "reuse StepDetail from Steps.tsx to show command output and follow a running item",
    },
    Home {
        name: "transcript-object-row",
        pattern: r"\bfunction (?:ObjectRow|SubagentRow|TasksRow)\b",
        scan: &["app/src/features/thread"],
        extensions: TSX,
        code: Code::All,
        homes: &[
            "app/src/features/thread/ObjectRow.tsx",
            "app/src/features/thread/Subagents.tsx",
            "app/src/features/thread/Steps.tsx",
        ],
        fix: "build a trace row that carries a mark on ObjectRow, as the subagent and tasks rows do",
    },
    Home {
        name: "browser-capture",
        pattern: r#""Page\.captureScreenshot""#,
        scan: &["crates/s1-daemon/src/browser"],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-daemon/src/browser/inspect.rs"],
        fix: "use Tab::capture so a screenshot cannot restore stale viewport dimensions during a resize",
    },
    Home {
        name: "editor-inline-attachment",
        pattern: r#"\bfunction (?:attachmentExtension|removeInline)\b|\bname:\s*["']attachment["'],\s*node:"#,
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/composer/editor.tsx"],
        fix: "use the shared inline attachment extension and removal command in composer/editor",
    },
    Home {
        name: "inline-document",
        pattern: r"\bfunction (?:inlineDocument|attachmentNode|editorDraft)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/composer/richDraft.ts"],
        fix: "build and read inline positions with the same UTF-16 offsets in composer/richDraft",
    },
    Home {
        name: "browser-client",
        pattern: r"\bClient\.(?:browser(?!Host)[A-Z]\w+|onBrowser|supportsBrowser)\(",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/store/browser.ts"],
        fix: "use the thread-scoped browser operations in store/browser.ts",
    },
    Home {
        name: "terminal-stream",
        pattern: r"\b(?:Client\.onTerminal\(|function\s+pendingTerminalInput\b)",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/store/terminal.ts"],
        fix: "use terminalFeed and pendingTerminalInput from store/terminal",
    },
    Home {
        name: "workbench-terminal-open",
        pattern: r"\bopenTerminal\(",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/workbench/actions.ts"],
        fix: "open and restart terminal panes through the workbench actions",
    },
    Home {
        name: "thread-model-display",
        pattern: r"\bfunction (?:threadModelLabel|agentKind)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/shared/models.ts"],
        fix: "use threadModelLabel or agentKind from shared/models.ts",
    },
    Home {
        name: "model-lookup",
        pattern: r"\.models\.find\(|\bfunction (?:displayModelName|modelVariant|modelFamilyName)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/store/models.ts"],
        fix: "look the model up with `modelOf(agent, modelId)` or a helper next to it",
    },
    Home {
        name: "thread-approvals",
        pattern: r"\bfunction (?:approvalsFor|groupApprovals)\b",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/store/session.ts"],
        fix: "read family approvals with approvalsFor from store/session.ts",
    },
    Home {
        name: "local-online",
        pattern: r"\bisOnline\(LOCAL\)",
        scan: APP,
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/store/session.ts"],
        fix: "ask `localOnline()`",
    },
    Home {
        name: "done-state",
        pattern: r"\bdone_mark\s*=\s*Some\(",
        scan: &[
            "crates/s1-daemon/src",
            "crates/s1-client-core/src",
            "crates/s1-protocol/src",
        ],
        extensions: RUST,
        code: Code::All,
        homes: &["crates/s1-protocol/src/model.rs"],
        fix: "change the done state with `Organization::mark_done` or `Organization::reopen`",
    },
    Home {
        name: "done-name",
        pattern: r"(?i)settled_?override|\.unsettle\(|settled_?at\b|auto_?settle|settle_?block|settled_?after_?days",
        scan: &[
            "crates/s1-daemon/src",
            "crates/s1-client-core/src",
            "crates/s1-protocol/src",
            "app/ext/s1-native/src",
            "app/src",
        ],
        extensions: &["rs", "ts", "tsx"],
        code: Code::All,
        homes: &[
            "crates/s1-daemon/src/store/schema.rs",
            "crates/s1-protocol/src/error.rs",
            "crates/s1-protocol/src/model.rs",
            "crates/s1-protocol/src/settings.rs",
            "crates/s1-protocol/src/worktree.rs",
        ],
        fix: "a finished chat is `done` everywhere; only the wire names and past migrations keep the old word",
    },
    Home {
        name: "project-in-chat",
        pattern: r#"from\s+["'](?:\.\./)+(?:features/)?workstream/|\.workstream\b(?!["'`])"#,
        scan: &["app/src/features/thread"],
        extensions: TSX,
        code: Code::All,
        homes: &[],
        fix: "the ordinary chat does not know projects: take a parameter, or ask `ChatHostContext` from app/src/features/thread/host.ts",
    },
    Home {
        name: "project-in-panel",
        pattern: r#"from\s+["'](?:\.\./)+(?:features/)?workstream/|\.workstream\b(?!["'`])"#,
        scan: &["app/src/features/workbench", "app/src/shared/panes.ts"],
        extensions: TSX,
        code: Code::All,
        homes: &[],
        fix: "the right panel does not know projects: a chat with a page of its own registers it with `setOwnPage` in app/src/shared/panes.ts",
    },
    Home {
        name: "panel-in-project",
        pattern: r"\b(?:\w+Workbench\w*|workbench(?:Open|Panes|Choice|IsMaximized|CoversChat))\b",
        scan: &["app/src/features/workstream"],
        extensions: TSX,
        code: Code::All,
        homes: &["app/src/features/workstream/page.ts"],
        fix: "a project has no right panel: open things with `showInProject` in app/src/features/workstream/viewer.ts",
    },
];

static TEST_MODULE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"#\[cfg\(test\)\]\s*(pub(\([a-z]+\))?\s+)?mod\b").expect("test module pattern")
});

fn test_start(path: &str, text: &str) -> Result<Option<usize>> {
    if path.contains("/tests/") || path.ends_with("/tests.rs") || crate::test_ids::is_test(path) {
        return Ok(Some(0));
    }
    Ok(TEST_MODULE.find(text)?.map(|found| found.start()))
}

fn violations(home: &Home, pattern: &Regex, path: &str, text: &str) -> Result<Vec<String>> {
    let from = match home.code {
        Code::All => 0,
        Code::Tests => match test_start(path, text)? {
            Some(start) => start,
            None => return Ok(Vec::new()),
        },
    };
    let mut problems = Vec::new();
    let lines = LazyLock::new(|| LineIndex::new(text));
    for found in pattern.find_iter(text) {
        let at = found?.start();
        if at >= from {
            let (line, col) = lines.position(at);
            problems.push(format!(
                "{path}:{line}:{col}: {} [home:{}]",
                home.fix, home.name
            ));
        }
    }
    Ok(problems)
}

fn check_rules(root: &Path, rules: &[Home]) -> Result<Vec<String>> {
    let mut groups = BTreeMap::new();
    for home in rules {
        ensure!(
            !home.pattern.contains(char::is_control),
            "check-homes: invisible control character in {}. Use a raw regex escape.",
            home.name
        );
        for path in home.homes {
            ensure!(
                root.join(path).exists(),
                "check-homes: missing owner {path} for {}",
                home.name
            );
        }
        let pattern = Regex::new(home.pattern)
            .with_context(|| format!("compiling the {} pattern", home.name))?;
        for start in home.scan {
            groups
                .entry(start)
                .or_insert_with(Vec::new)
                .push((home, pattern.clone()));
        }
    }
    let mut problems = Vec::new();
    for (start, group) in groups {
        let scope = root.join(start);
        ensure!(scope.exists(), "check-homes: missing scan path {start}");
        for path in files(&scope, &[]) {
            let shown = relative(root, &path);
            let Some(ext) = path.extension().and_then(|ext| ext.to_str()) else {
                continue;
            };
            let mut text = None;
            for (home, pattern) in &group {
                if !home.extensions.contains(&ext)
                    || home.homes.iter().any(|owner| {
                        shown == *owner || (owner.ends_with('/') && shown.starts_with(owner))
                    })
                {
                    continue;
                }
                let source = match &text {
                    Some(source) => source,
                    None => text.insert(
                        fs::read_to_string(&path).with_context(|| format!("reading {shown}"))?,
                    ),
                };
                problems.extend(
                    violations(home, pattern, &shown, source)
                        .with_context(|| format!("checking {shown} for {}", home.name))?,
                );
            }
        }
    }
    Ok(problems)
}

pub fn check(root: &Path) -> Result<Vec<String>> {
    check_rules(root, HOMES)
}

pub fn run(root: &Path) -> Result<bool> {
    let problems = check(root)?;
    for problem in &problems {
        eprintln!("{problem}");
    }
    if problems.is_empty() {
        println!(
            "check-homes: {} construct(s) stay in their home",
            HOMES.len()
        );
    } else {
        eprintln!(
            "check-homes: {} problem(s); each construct has one home listed in xtask/src/homes.rs",
            problems.len()
        );
    }
    Ok(problems.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(code: Code) -> Home {
        Home {
            name: "sample",
            pattern: r"\bsleep\(",
            scan: &[],
            extensions: RUST,
            code,
            homes: &[],
            fix: "wait for a signal",
        }
    }

    fn found(code: Code, path: &str, text: &str) -> Vec<String> {
        let home = home(code);
        let pattern = Regex::new(home.pattern).unwrap();
        violations(&home, &pattern, path, text).unwrap()
    }

    #[test]
    fn reports_the_position_and_the_fix() {
        assert_eq!(
            found(Code::All, "a.rs", "fn a() {\n    sleep(1);\n}\n"),
            vec!["a.rs:2:5: wait for a signal [home:sample]"]
        );
    }

    #[test]
    fn test_rules_skip_production_code() {
        let text = "fn a() { sleep(1); }\n#[cfg(test)]\nmod tests { fn b() { sleep(2); } }\n";
        assert_eq!(found(Code::Tests, "src/a.rs", text).len(), 1);
        assert_eq!(found(Code::Tests, "crates/x/tests/a.rs", text).len(), 2);
        assert!(found(Code::Tests, "src/a.rs", "fn a() { sleep(1); }\n").is_empty());
        let gated_item = "#[cfg(test)]\nconst A: u8 = 1;\nfn a() { sleep(1); }\n";
        assert!(found(Code::Tests, "src/a.rs", gated_item).is_empty());
        assert_eq!(found(Code::Tests, "src/driver/tests.rs", text).len(), 2);
    }

    #[test]
    fn shared_controls_are_detected_outside_their_modules() {
        for (name, source) in [
            ("control-table", "export const control = { 28: row };"),
            ("split-button", "function MergeSplitButton(props) {}"),
            ("menu-light", "export function menuRow(level) {}"),
            ("object-menu", "function FileItems(props) {}"),
            ("object-menu", "const command = `gh pr checkout ${number}`;"),
            ("pull-request-question", "body: t(\"review.closeHint\"),"),
            ("pointer-corridor", "function withinCorridor(point) {}"),
            ("row-hold", "export function keepRowLit(open) {}"),
            ("widest-text", "export function Widest(props) {}"),
            ("sortable-list", "function SortableQueue(props) {}"),
            ("pairing-invite", "export function followInvite(id) {}"),
            ("computer-invite", "await waitForComputer(id);"),
            ("connect-link-switch", "await unlinkConnectHost(envId);"),
            ("thread-tools", "export function toggleThreadWorkbench() {}"),
            ("context-ring", "export function MeterGlyph() {}"),
            ("context-ring", "export function GaugeArc() {}"),
            ("landing-sentence", "export function ReturnKey(props) {}"),
            ("landing-sentence", "function createPen() {}"),
            ("checkout-removal", "await removeWorktree(path, envId);"),
            ("video", "<Video src={url()} controls />"),
            (
                "kept-page",
                "<View class=\"absolute inset-0\" classList={{ invisible: !props.shown }}>",
            ),
            (
                "review-draft-submit",
                "async function submitReviewDraft() {}",
            ),
        ] {
            let rule = HOMES.iter().find(|home| home.name == name).unwrap();
            let pattern = Regex::new(rule.pattern).unwrap();
            assert_eq!(
                violations(rule, &pattern, "src/copy.tsx", source)
                    .unwrap()
                    .len(),
                1,
                "{name}"
            );
            assert!(!pattern.is_match("function MeterGlyphPreview() {}").unwrap());
        }
    }

    #[test]
    fn a_file_home_does_not_allow_similarly_named_files() {
        let root = tempfile::tempdir().unwrap();
        for file in ["tools.ts", "tools.tsx"] {
            fs::write(root.path().join(file), "sleep(1)").unwrap();
        }
        let rule = Home {
            scan: &["."],
            extensions: TSX,
            homes: &["tools.ts"],
            ..home(Code::All)
        };
        let found = check_rules(root.path(), &[rule]).unwrap();
        assert_eq!(found, ["tools.tsx:1:1: wait for a signal [home:sample]"]);
    }

    #[test]
    fn regression_rules_separate_failures_from_intentional_operations() {
        for (name, bad, good) in [
            (
                "own-input",
                "const typesText = event => event.key.length === 1",
                "if (typesText(event)) search(event.key)",
            ),
            (
                "compact-command",
                "text.trim().toLowerCase() === \"/compact\"",
                "{ name: \"compact\", token: \"/compact\" }",
            ),
            (
                "project-in-panel",
                "const owner = thread.workstream ? thread : undefined;",
                "const RETIRED_KIND = \"workstream\";",
            ),
            (
                "panel-in-project",
                "onPress={() => openWorkbench(\"linked\")}",
                "onPress={() => showInProject(project, view)}",
            ),
            (
                "project-in-chat",
                "import { waitsFor } from \"../workstream/chatLine\";",
                "import { waitsFor } from \"./host\";",
            ),
            (
                "project-in-chat",
                "const leads = () => !!scope.thread()?.workstream;",
                "workstream: () => t(\"move.workstream\"),",
            ),
            (
                "terminal-stream",
                "function pendingTerminalInput(env) {}",
                "const input = pendingTerminalInput(env)",
            ),
            (
                "workbench-terminal-open",
                "await openTerminal(thread, env)",
                "reopenTerminal()",
            ),
            (
                "kept-scroll",
                "<Scroll contentOffset={{ y: saved.get(key()) ?? 0 }}>",
                "<Scroll {...keptScroll(() => key())}>",
            ),
            (
                "workbench-opening",
                "function startWorkbenchPane() {}",
                "const opening = startWorkbenchPane(owner, pane)",
            ),
            (
                "press-feedback",
                "class=\"hover:bg-surface-2 active:bg-surface-3\"",
                "class=\"group-active:bg-focus\" plan={{ active: true }}",
            ),
            (
                "press-feedback",
                "classList={{ \"active:opacity-75\": solid() }}",
                "class={`motion-reduce:active:scale-100 ${pressScale}`}",
            ),
            (
                "popup-trigger-press",
                "<Popover open={open()} onOpenChange={(v) => open.set(v)} trigger={<IconButton label={t(\"a\")} icon=\"info\" />}>",
                "<Popover open={open()} trigger={<IconButton opensPopup label={t(\"a\")} icon=\"info\" />}><IconButton label=\"b\" icon=\"x\" /></Popover>",
            ),
            (
                "popup-trigger-press",
                "<Menu label={l} trigger={(ref) => <Button size=\"small\" label=\"\" />}>",
                "<ContextMenu trigger={<Button label=\"a\" />}>",
            ),
            (
                "setting-cell",
                "<View class=\"mx-3 flex-row border-t border-line-1 py-2\">",
                "<View class={`flex-row py-2 ${settingCell}`}>",
            ),
            (
                "setting-rows",
                "<View class=\"min-h-10 flex-row border-t border-line-1 py-1.5\">",
                "<SettingRows><View class={`min-h-10 flex-row py-1.5 ${settingCell}`} /></SettingRows>",
            ),
            (
                "popup-width",
                "<Popover open={open()} onOpenChange={open.set}>\n  <View class=\"w-[260px] gap-2 p-3\" />\n</Popover>",
                "<Popover open={open()} size=\"medium\" onOpenChange={open.set}>\n  <View class=\"min-w-0 max-w-[96px] gap-2 p-3\" />\n</Popover>",
            ),
            (
                "popup-width",
                "<View class=\"gap-1 p-3\" style={{ width: hoverWidth(320) }} />",
                "<InteractiveHoverCard label={label} size=\"large\" trigger={mark}>{() => <View class=\"gap-1 p-3\" />}</InteractiveHoverCard>",
            ),
            (
                "link-cursor-use",
                "class={`h-7 ${linkCursor} px-2`}",
                "<Pressable shape=\"link\" opensUrl label={label()} />",
            ),
            (
                "link-cursor",
                "class=\"h-7 cursor-pointer px-2\"",
                "class={`h-7 ${linkCursor} cursor-default px-2`}",
            ),
            (
                "transcript-object-row",
                "function ObjectRow() {}",
                "<ObjectRow title={title()} />",
            ),
            (
                "scrolling-label",
                "function ScrollingLabel() {}",
                "<ListItem scrollLabel={open()} />",
            ),
            (
                "thread-row-motion",
                "function threadRows(items) {}",
                "threadRows(pinned)",
            ),
            (
                "pull-request-cleanup",
                "pullRequestRunAction(target, head, { action: \"deleteBranch\" })",
                "tidy.deleteBranch()",
            ),
            (
                "action-drawer",
                "function ActionDrawer(props) {}",
                "<ActionDrawer face={face()} menu={menu} testID=\"tools-next\" animate={animate} />",
            ),
            (
                "host-load",
                "void Client.hostLoad(env)",
                "const load = hostLoad(() => props.thread.envId);",
            ),
            (
                "motion-primitives",
                "function Ticker(props) {}",
                "<Ticker value={face()} swap={face().label}>{label}</Ticker>",
            ),
            (
                "motion-primitives",
                "function settlingShift() {}",
                "const column = settlingShift();",
            ),
            (
                "motion-primitives",
                "function FoldCount(props) {}",
                "<FoldCount open={open}>{count}</FoldCount>",
            ),
            (
                "no-toast",
                "showToast(() => failureText(result.code), { tone: \"error\" })",
                "report(result)",
            ),
            (
                "no-toast",
                "import { Toast, ToastManager } from \"nsh/base\";",
                "import { Button as BaseButton } from \"nsh/base\";",
            ),
            (
                "top-notice",
                "showNotice({ kind: \"copied\" })",
                "offerUndo({ key: \"done\" })",
            ),
            (
                "failure-log",
                "console.error(\"Could not save\", error)",
                "logProblem(\"Could not save\", error)",
            ),
            (
                "write-turn",
                "function inTurn(key, run) {}",
                "void inTurn(key, run)",
            ),
            (
                "failure-slot",
                "function failureSlot() {}",
                "const failure = failureSlot()",
            ),
            (
                "conversation-scroll",
                "function followsEnd(previous, next) {}",
                "followsEnd(last, event, pinned)",
            ),
            (
                "conversation-scroll",
                "function rowText(bound, read) {}",
                "const text = rowText(bound, read)",
            ),
            (
                "scrollbar-look",
                "const bar = { vertical: { class: \"absolute right-0 w-2\", thumbClass: \"bg-track\" } }",
                "<Switch thumbClass=\"bg-knob\" scrollbar={pinnedScrollbar} />",
            ),
            (
                "recent-views",
                "function rememberRecent<T>() {}",
                "rememberRecent(sizes, key, size, 200)",
            ),
            (
                "thread-families",
                "function threadFamilies() {}",
                "threadFamilies(allThreads()).children(thread)",
            ),
            (
                "horizontal-measurements",
                "function horizontalMeasurements() {}",
                "const positions = horizontalMeasurements()",
            ),
            (
                "first-by",
                "function firstBy<T>() {}",
                "const first = firstBy(items, item => item.id)",
            ),
            (
                "partition-point",
                "function partitionPoint<T>() {}",
                "partitionPoint(rows, row => row.index < start)",
            ),
            (
                "connect-host-subscription",
                "await Client.waitConnectHost(id, revision)",
                "const current = connectHosts()[id]",
            ),
            (
                "machine-name",
                "export function machineName(env) {}",
                "const name = machineName(env)",
            ),
            (
                "peer-lists",
                "function canLinkFrom(directory, id) {}",
                "canLinkFrom(directory, source)",
            ),
            (
                "peer-paths",
                "function AccessMeter(props) {}",
                "<AccessMeter access={link.access} />",
            ),
            (
                "peer-access",
                "function UnlinkButton(props) {}",
                "<UnlinkButton link={link} />",
            ),
            (
                "granted-scopes",
                "function GrantedScopes(props) {}",
                "<GrantedScopes scopes={scopes} />",
            ),
            (
                "connection-permissions",
                "function ConnectionPermissions() {}",
                "<ConnectionPermissions env={env()} />",
            ),
            (
                "session-permission-check",
                "function hasPermission() {}",
                r#"hasPermission(envId, "settingsWrite")"#,
            ),
            (
                "skeleton",
                "<View class={`h-2 rounded-full bg-surface-3 ${width()}`} />",
                "<View class=\"h-1 rounded-full bg-surface-3\"><View class={fill()} /></View>",
            ),
            (
                "browser-capture",
                r#"session.call("Page.captureScreenshot", params)"#,
                "self.capture(params)",
            ),
            (
                "editor-inline-attachment",
                r#"defineExtension({ name: "attachment", node: spec })"#,
                "attachmentExtension(render)",
            ),
            (
                "inline-document",
                "function inlineDocument(text, attachments) {}",
                "inlineDocument(text, attachments)",
            ),
            (
                "browser-client",
                "Client.onBrowser(env, id, tab, receive)",
                "listenBrowser(thread, tab, receive)",
            ),
            (
                "browser-client",
                "Client.browserOpen(env, id, url)",
                "Client.browserHostResult(id, value)",
            ),
            (
                "asset-url",
                "Client.assetUrl(subject, purpose, false)",
                "assetResource(subject)",
            ),
            (
                "chat-image",
                "Client.toolOutputImageRead(key)",
                "chatImage(source)",
            ),
            (
                "history-window",
                "struct HistoryWindow {}",
                "let size = HistoryWindow::RECENT.items;",
            ),
            (
                "done-state",
                "organization.done_mark = Some(DoneMark::Open);",
                "organization.mark_done(now);",
            ),
            (
                "done-name",
                "let at = organization.settled_at;",
                "let at = organization.done_at;",
            ),
            (
                "claude-session-files",
                "fn session_file(root: &Path) {}",
                "crate::tasks::session_file(root, session, agent, path)",
            ),
            (
                "native-child",
                "INSERT INTO native_children VALUES (1)",
                "store.native_child(parent, key, title, model, at)",
            ),
            (
                "timeline-reader",
                "fn read_timeline<T>() {}",
                "store.read_timeline(load)",
            ),
            (
                "command-preview",
                "fn compact_command(item: &mut Item) {}",
                "item.compact_command();",
            ),
            (
                "conditional-reads",
                "struct Conditional<O>(O);",
                "type File = Conditional<WorkspaceFileRead>;",
            ),
            (
                "read-cache",
                "struct ReadCache<K, V> {}",
                "ReadCache::new(1, 1)",
            ),
            (
                "latest-write",
                "function devicePreference(key, value) {}",
                "const theme = devicePreference(key, value, codec)",
            ),
            (
                "daemon-ownership-locks",
                r#"home.join("client-launch.lock")"#,
                "home.join(s1_protocol::platform::CLIENT_LAUNCH_LOCK)",
            ),
            (
                "split-messages",
                "let packed = DeflateEncoder::new(Vec::new(), level);",
                "let archive = GzDecoder::new(bytes);",
            ),
            (
                "socket-upgrade",
                "let key = generate_key();",
                "let offer = Upgrade::offer();",
            ),
            (
                "client-replies",
                "self.writer.send_json(&reply).await?;",
                "self.out.send(reply).await?;",
            ),
            (
                "bridge-clock",
                "let started = nsh_core::time::now();",
                "let started = crate::clock::elapsed();",
            ),
            (
                "background-work",
                "Owner::detached().run(|| spawn(upload));",
                "crate::background::run(upload);",
            ),
            (
                "snapshot-resource",
                "function snapshotResource<T>() {}",
                "snapshotResource(key, peek, read)",
            ),
            (
                "update-submission",
                "await Client.startUpdates(scope, env, agent, keys)",
                "await requestUpdates()",
            ),
            (
                "update-submission",
                "Client.installUpdates(id, count)",
                "updateAction().press?.()",
            ),
            (
                "update-submission",
                "retryUpdates(id)",
                "updateAction().press?.()",
            ),
            (
                "popover-content",
                "<InPopover.Provider value={true}>",
                "const nested = InPopover();",
            ),
            (
                "page-turns",
                "store.turns_for(id, &items)",
                "page_turns(store, id, &items)?",
            ),
            (
                "turn-query-errors",
                "store.turns_for(id, &items)\n.unwrap_or_default()",
                "store.turns_for(id, &items)?",
            ),
            (
                "draft-store",
                "struct DraftStore {}",
                "let saved = DraftStore::default();",
            ),
            (
                "web-overlay-history",
                "function clickAndWaitForHistory(item) {}",
                "await clickAndWaitForHistory(item)",
            ),
            (
                "web-transcript",
                "function topmostWorked(turns) {}",
                "await topmostWorked(turns)",
            ),
            (
                "system-hostname",
                "nix::unistd::gethostname()",
                "system_hostname()",
            ),
            (
                "json-decode",
                "serde_json::from_str(saved).unwrap_or_default()",
                "serde_json::from_slice(&bytes)?",
            ),
            (
                "json-decode",
                "serde_json::from_slice(&bytes)\n.unwrap_or_default()",
                "cache.and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()",
            ),
            (
                "storage-errors",
                "writeStored(key, value).catch(() => {});",
                "return writeStored(key, value);",
            ),
            (
                "storage-errors",
                "void writeStored(key, value);",
                "writeStored(key, value).catch(saveFailed);",
            ),
            (
                "web-turn-order",
                r#"list.getByTestId("worked").first()"#,
                r#"list.getByTestId("worked").filter({ hasText: title })"#,
            ),
            (
                "web-seeded-thread",
                "function openSeededThread(page) {}",
                "await openSeededThread(page)",
            ),
            (
                "web-one-shot-read",
                "expect((await row.boundingBox())!.height).toBe(28);",
                "await expect.poll(async () => (await row.boundingBox())?.height).toBe(28);",
            ),
            (
                "web-one-shot-read",
                "expect(Math.abs(await left(\"a\") - start)).toBeLessThan(1);",
                "expect((await call(origin, \"thread.delete\", { thread_id })).ok).toBe(true);",
            ),
            (
                "web-one-shot-read",
                "expect(await page.getByText(\"a\").innerText()).toBe(\"a\");",
                "expect(await written.promise).toBe(\"a\"); expect(places[0]).toBe(await top(row));",
            ),
            (
                "web-one-shot-read",
                "expect(await order()).toEqual([\"a\"]);",
                "await expect(await ask()).toContainText(\"Linked\");",
            ),
            (
                "web-unread-reply",
                "  for (const id of made) await call(origin, \"thread.delete\", { id });",
                "  expect((await call(origin, \"thread.delete\", { id })).ok).toBe(true);",
            ),
            (
                "fade-mask",
                "<View style={{ maskImage: edge }} />",
                "<Scroll {...scrollEdges(view)} />",
            ),
            (
                "web-test-delay",
                "page.waitForTimeout(500)",
                "page.waitForEvent('popup')",
            ),
            (
                "app-test-delay",
                "phone.wait(300)",
                "app.waitFor('id:approval-once')",
            ),
            (
                "app-ready",
                "await app.waitUntil(() => app.enabled(\"id:nav-new\"));",
                "await appReady(app);",
            ),
            (
                "app-ready",
                "const app = await open(\"./App.tsx\", { storage: {} });\n  await app.press(\"id:nav-new\");",
                "const app = await open(\"./App.tsx\", { storage: {} });\n  await appReady(app);\n  await app.press(\"id:nav-new\");",
            ),
            (
                "app-ready",
                "const app = await open(\"../App.tsx\", {});\n  await app.waitFor(\"id:sidebar\", { timeout: 10000 });\n  await app.press(\"id:nav-settings\");",
                "const app = await open(\"../App.tsx\", {});\n  await app.waitFor(\"text:Worked for\");\n  await app.press(\"id:nav-settings\");",
            ),
            (
                "visual-capture",
                "try { await app.screenshot(path); } catch {}",
                "await app.screenshot(path);",
            ),
            (
                "outside-press",
                "<Overlay onPressOutside={closeEverything}>",
                "<Popover onOpenChange={open.set}>",
            ),
        ] {
            let rule = HOMES.iter().find(|home| home.name == name).unwrap();
            let re = Regex::new(rule.pattern).unwrap();
            assert!(re.is_match(bad).unwrap(), "{name}: {bad}");
            assert!(!re.is_match(good).unwrap(), "{name}: {good}");
        }
    }

    #[test]
    fn invalid_home_configuration_is_reported_before_scanning() {
        let root = tempfile::tempdir().unwrap();
        for rule in [
            Home {
                pattern: "\u{8}function",
                ..home(Code::All)
            },
            Home {
                homes: &["absent.ts"],
                ..home(Code::All)
            },
            Home {
                scan: &["absent"],
                ..home(Code::All)
            },
        ] {
            assert!(check_rules(root.path(), &[rule]).is_err());
        }
    }

    #[test]
    fn executable_test_scripts_go_through_the_shared_installer() {
        let home = HOMES
            .iter()
            .find(|home| home.name == "test-executable-script")
            .unwrap();
        let pattern = Regex::new(home.pattern).unwrap();
        let count = |text: &str| {
            violations(home, &pattern, "crates/x/tests/a.rs", text)
                .unwrap()
                .len()
        };
        assert_eq!(
            count("fs::write(&hook, \"#!/bin/sh\\nexit 1\\n\").unwrap();"),
            1
        );
        assert_eq!(
            count(
                "std::fs::write(&tool, script).unwrap();\n    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o700)).unwrap();"
            ),
            1
        );
        assert_eq!(
            count(
                "std::fs::write(dir.join(\"a\"), \"x\").unwrap();\n    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();"
            ),
            0
        );
        assert_eq!(
            count(
                "fs::write(&file, \"data\").unwrap();\n    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();"
            ),
            0
        );
    }

    #[test]
    fn every_pattern_compiles() {
        for home in HOMES {
            Regex::new(home.pattern).unwrap();
        }
    }
}
