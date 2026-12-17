import { View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { detailsRowVisible, resetDetailsRows, sectionOpen, setDetailsRowVisible, setSectionOpen, toolPanel, type DetailsRow, type ToolPanel } from "../../shared/layout";
import { sustained } from "../../lib/reactive";
import { openWorkbench } from "../../shared/panes";
import { isOnline, LOCAL } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { MeterGlyph } from "../../ui/ContextBar";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { isNarrow } from "../../ui/layout";
import { MenuItem, MenuSeparator } from "../../ui/Menu";
import { focusRing, type Tone } from "../../ui/styles";
import { Spinner } from "../../ui/motion";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { ROUTINE_DELAY_MS } from "../thread/DeliveryLine";
import { canOpenSideChat, launcherBlocked, openRecentSideChat, openRecentTerminal, startingSideChat } from "./actions";
import { openRecentBrowser } from "./browser/state";
import { CrewSummary } from "./AgentCrew";
import { ChangeCounts, ChangesSummary, changeLines } from "./ChangesSummary";
import { attentionNote, type AttentionBadge } from "./DetailsParts";
import { editorLabel, preferredEditorFor } from "./editors";
import { gitAttention, type GitControls } from "./GitActions";
import { quickActions } from "./gitFlow";
import { linkedNote, LinkedSummary } from "./LinkedSummary";
import { contextShare, limitLeft, meterLimits, meterNote, meterSpeed, meterTitle, tightestLimit } from "./meter";
import { MeterSummary, percentText } from "./MeterSummary";
import { environmentLabel, offersEditor, OpenInSummary, opensInEditor } from "./OpenInSummary";
import { TasksSummary, tasksNote } from "./TasksSummary";
import { formatSpeed } from "../usage/usage";
import { linksVisible, toggleDetails } from "./tools";

export type Direct = "files" | "terminal" | "browser" | "side";
export type Tool = ToolPanel | Direct;
export type Badge = AttentionBadge & { ready?: boolean };

export const quiet: Badge = { waiting: 0, failed: false, running: false };

export type ToolsState = {
  thread: ThreadView;
  crew: () => Badge & { count: number };
  links: () => Badge;
  git: GitControls;
  register: (kind: Tool, view: ViewRef) => void;
};

export const isDirect = (kind: Tool): kind is Direct => kind === "files" || kind === "terminal" || kind === "browser" || kind === "side";

export function toolLabel(kind: Tool, thread: ThreadView): string {
  const labels: Record<Tool, () => string> = {
    changes: () => t("details.changes"),
    links: () => t("tools.links"),
    crew: () => t("tools.crew"),
    tasks: () => t("tools.plan"),
    files: () => t("workbench.files"),
    terminal: () => t("workbench.terminal"),
    browser: () => t("browser.title"),
    side: () => t("workbench.sideChat"),
    context: () => meterTitle(thread),
    location: () => offersEditor(thread) ? t("tools.openIn") : t("details.row.location"),
  };
  return labels[kind]();
}

function toolIcon(kind: Tool, thread: ThreadView): IconName {
  const icons: Record<Tool, () => IconName> = {
    changes: () => "diff",
    links: () => "pull-request",
    crew: () => "subagents",
    tasks: () => "plan",
    files: () => "folder",
    terminal: () => "terminal",
    browser: () => "web",
    side: () => "chat",
    context: () => "usage",
    location: () => {
      if (offersEditor(thread)) return "code";
      return thread.envId === LOCAL ? "laptop" : "cloud";
    },
  };
  return icons[kind]();
}

const rowLabels: Record<DetailsRow, () => string> = {
  location: () => t("details.row.location"),
  editor: () => t("details.row.editor"),
  branch: () => t("details.row.branch"),
  pr: () => t("workbench.pr"),
  issues: () => t("issue.issues"),
  changes: () => t("details.changes"),
  git: () => t("tools.gitActions"),
  subagents: () => t("tools.crew"),
  tasks: () => t("tools.plan"),
  context: () => t("tools.meter"),
};

export function RowsMenu() {
  return (
    <>
      <Each of={Object.keys(rowLabels) as DetailsRow[]}>
        {(row) => <MenuItem label={rowLabels[row()]()} checkable checked={detailsRowVisible(row())} closeOnSelect={false}
          testID={`details-row-${row()}`}
          onSelect={() => { toolPanel.set(null); setDetailsRowVisible(row(), !detailsRowVisible(row())); }} />}
      </Each>
      <MenuSeparator />
      <MenuItem label={t("details.resetRows")} onSelect={resetDetailsRows} />
      <MenuItem label={t("details.hide")} testID="details-hide" onSelect={toggleDetails} />
    </>
  );
}

export const crewShown = (state: ToolsState) => detailsRowVisible("subagents") && state.crew().count > 0;
export const toolShown: Record<ToolPanel, (state: ToolsState) => boolean> = {
  changes: () => detailsRowVisible("changes"),
  links: () => linksVisible(),
  crew: crewShown,
  tasks: () => detailsRowVisible("tasks"),
  context: () => detailsRowVisible("context"),
  location: () => detailsRowVisible("location"),
};

export function gitBadge(state: ToolsState): Badge | undefined {
  if (!detailsRowVisible("git") || !isOnline(state.thread.envId)) return undefined;
  const attention = gitAttention(state.git);
  if (!attention.running && !attention.conflicts && !attention.ready) return undefined;
  return { waiting: 0, failed: attention.conflicts, running: attention.running, ready: attention.ready !== null };
}

export function toolBadge(kind: Tool, state: ToolsState): Badge | undefined {
  if (kind === "crew") return state.crew();
  if (kind === "changes") return gitBadge(state);
  return kind === "links" ? state.links() : undefined;
}

export function toolStatus(kind: Tool, state: ToolsState): string | undefined {
  if (kind === "context") return meterNote(state.thread, percentText);
  if (kind !== "changes") {
    const badge = toolBadge(kind, state);
    return badge ? attentionNote(badge)?.text : undefined;
  }
  if (!gitBadge(state)) return undefined;
  const attention = gitAttention(state.git);
  if (attention.running) return t("tools.running");
  if (attention.conflicts) return quickActions.conflicts.label();
  return attention.ready ? quickActions[attention.ready].label() : undefined;
}

export function Marker(props: { badge?: Badge; testID: string }) {
  return (
    <If when={props.badge}>
      {(status) => (
        <If when={status().waiting} else={
          <If when={status().failed || status().running || status().ready}>
            <View testID={props.testID} class="absolute right-0.5 top-0.5 size-2 rounded-full border border-raised"
              classList={{ "bg-destructive": status().failed, "bg-focus": !status().failed && status().running,
                "bg-fg-2": !status().failed && !status().running }} />
          </If>
        }>
          <View testID={props.testID} class="absolute -right-1 -top-1 h-4 min-w-4 items-center justify-center rounded-full border border-raised bg-warning px-0.5">
            <Txt size="kbd" tone="on-ink" weight="medium" tabular>{status().waiting > 9 ? "9+" : String(status().waiting)}</Txt>
          </View>
        </If>
      )}
    </If>
  );
}

export function Glyph(props: { kind: Tool; thread: ThreadView; tone: Tone; hover: boolean }) {
  const used = () => props.kind === "context" ? contextShare(props.thread) : null;
  const left = () => props.kind === "context" ? limitLeft(tightestLimit(meterLimits(props.thread))) : null;
  const creating = sustained(() => props.kind === "side" && startingSideChat(props.thread), ROUTINE_DELAY_MS);
  return (
    <If when={used() !== null || left() !== null} else={
      <If when={creating()} else={<Icon name={toolIcon(props.kind, props.thread)} size={16} tone={props.tone} hoverTone={props.hover ? "1" : undefined} />}>
        <Spinner size={16} label={t("workbench.creatingSideChat")} />
      </If>
    }>
      <MeterGlyph used={used()} left={left()} base={props.tone === "1" ? "fg-1" : "fg-2"} />
    </If>
  );
}

export function SummaryContent(props: { thread: ThreadView; kind: ToolPanel }) {
  const cached = () => !isOnline(props.thread.envId) && props.kind !== "location" && props.kind !== "tasks";
  return (
    <>
      <If when={cached()}>
        <View class="px-3 pb-1.5"><Txt tone="warning" size="small">{t("tools.cached")}</Txt></View>
      </If>
      <If when={props.kind === "changes"}><ChangesSummary thread={props.thread} /></If>
      <If when={props.kind === "links"}><LinkedSummary thread={props.thread} /></If>
      <If when={props.kind === "crew"}><CrewSummary thread={props.thread} /></If>
      <If when={props.kind === "tasks"}><TasksSummary thread={props.thread} /></If>
      <If when={props.kind === "context"}><MeterSummary thread={props.thread} /></If>
      <If when={props.kind === "location"}><OpenInSummary thread={props.thread} /></If>
    </>
  );
}

export function blockedReason(kind: Tool, thread: ThreadView) {
  if (kind === "side" && !canOpenSideChat(thread)) return launcherBlocked("side");
  return kind === "terminal" || kind === "browser" ? launcherBlocked(kind) : null;
}

function openDirect(kind: Direct, thread: ThreadView) {
  const open: Record<Direct, () => void> = {
    files: () => openWorkbench("files"),
    terminal: () => void openRecentTerminal(thread),
    browser: () => void openRecentBrowser(thread),
    side: () => void openRecentSideChat(thread),
  };
  open[kind]();
}

export function press(kind: Tool, thread: ThreadView) {
  if (blockedReason(kind, thread)) return;
  if (isDirect(kind)) openDirect(kind, thread);
  else toolPanel.set(toolPanel() === kind ? null : kind);
}

export function pressRow(kind: Tool, thread: ThreadView) {
  if (blockedReason(kind, thread)) return;
  if (isDirect(kind)) openDirect(kind, thread);
  else setSectionOpen(kind, !sectionOpen(kind));
}

export function rowNote(kind: Tool, state: ToolsState): JSX.Element {
  const thread = state.thread;
  const status = (badge: Badge, fallback?: string) => {
    const note = attentionNote(badge, fallback);
    return note ? <Txt size="small" tone={note.tone} lines={1} shrink>{note.text}</Txt> : undefined;
  };
  const plain = (text: string | undefined) => text ? <Txt size="small" tone="3" lines={1} shrink tabular>{text}</Txt> : undefined;
  const notes: Record<Tool, () => JSX.Element> = {
    changes: () => {
      const lines = changeLines(thread);
      return lines && lines.insertions + lines.deletions > 0 ? <ChangeCounts thread={thread} /> : plain(toolStatus("changes", state));
    },
    links: () => status(state.links(), linkedNote(thread)),
    crew: () => status(state.crew(), state.crew().count === 1 ? t("tools.task") : t("tools.tasks", { count: state.crew().count })),
    tasks: () => plain(tasksNote(thread)),
    files: () => undefined,
    terminal: () => undefined,
    browser: () => undefined,
    side: () => undefined,
    context: () => {
      const share = contextShare(thread);
      const speed = meterSpeed(thread);
      return plain([share === null ? undefined : percentText(share), speed ? formatSpeed(speed.last) : undefined].filter(Boolean).join(" · "));
    },
    location: () => {
      const editor = opensInEditor(thread) ? preferredEditorFor(thread) : undefined;
      if (!editor && offersEditor(thread)) return undefined;
      return <Txt size="small" tone={isOnline(thread.envId) ? "3" : "warning"} lines={1} shrink>
        {editor ? editorLabel(editor.kind) : environmentLabel(thread)}
      </Txt>;
    },
  };
  return notes[kind]();
}

export function RailButton(props: {
  testID: string; label: string; hint?: string; active: boolean; disabled?: boolean; expanded?: boolean;
  tip: boolean; register?: (view: ViewRef) => void; onPress: () => void; onLayout?: (y: number) => void; onLeave?: () => void;
  children: JSX.Element;
}) {
  return (
    <View role="button" ref={props.register} testID={props.testID}
      accessibilityLabel={props.label} accessibilityHint={props.hint}
      accessibilityState={{ disabled: props.disabled === true, expanded: props.expanded }}
      tooltip={props.tip ? <Tip label={props.label} placement="left" /> : undefined}
      class={`group relative shrink-0 items-center justify-center rounded-(--radius-row) ${focusRing}`}
      classList={{ "size-7": !isNarrow(), "size-11": isNarrow(), "bg-surface-3": props.active,
        "hover:bg-surface-2 active:bg-surface-3": !props.active, "opacity-40": props.disabled === true, "cursor-pointer": props.disabled !== true }}
      onLayout={({ bounds }) => props.onLayout?.(bounds.origin.y)}
      onMouseLeave={props.onLeave}
      onPress={props.onPress}>
      {props.children}
    </View>
  );
}
