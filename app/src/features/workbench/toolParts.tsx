import { signal, View, type Bounds, type JSX, type ScrollEvent, type Signal, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { DiffCounts } from "../../shared/DiffCounts";
import { detailsRowVisible, resetDetailsRows, setDetailsRowVisible, toolPanel, type DetailsRow, type ToolPanel } from "../../shared/layout";
import { openWorkbench } from "../../shared/panes";
import { isOnline, LOCAL } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { MeterGlyph } from "../../ui/ContextBar";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { isNarrow } from "../../ui/layout";
import { MenuItem, MenuSeparator } from "../../ui/Menu";
import { focusRing, type Tone } from "../../ui/styles";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { canOpenSideChat, launcherBlocked, openRecentSideChat, openRecentTerminal } from "./actions";
import { CrewSummary } from "./AgentCrew";
import { ChangesSummary, changeLines } from "./ChangesSummary";
import { attentionNote, type AttentionBadge } from "./DetailsParts";
import { editorLabel, preferredEditorFor } from "./editors";
import { gitAttention, type GitControls } from "./GitActions";
import { quickActions } from "./gitFlow";
import { linkedNote, LinkedSummary } from "./LinkedSummary";
import { contextShare, limitLeft, meterLimits, meterNote, meterSpeed, meterTitle, tightestLimit } from "./meter";
import { MeterSummary, percentText } from "./MeterSummary";
import { environmentLabel, OpenInSummary, opensInEditor } from "./OpenInSummary";
import { TasksSummary, tasksNote } from "./TasksSummary";
import { formatSpeed } from "../usage/usage";
import { linksVisible, toggleDetails } from "./tools";

export type Direct = "files" | "terminal" | "side";
export type Tool = ToolPanel | Direct;
export type Badge = AttentionBadge & { ready?: boolean };

export const FADE = 24;
export const quiet: Badge = { waiting: 0, failed: false, running: false };

export type ToolsState = {
  thread: ThreadView;
  crew: () => Badge & { count: number };
  links: () => Badge;
  git: GitControls;
  register: (kind: Tool | "expand", view: ViewRef) => void;
  swapped: Signal<boolean>;
};

export const isDirect = (kind: Tool): kind is Direct => kind === "files" || kind === "terminal" || kind === "side";

export function toolLabel(kind: Tool, thread: ThreadView): string {
  const labels: Record<Tool, () => string> = {
    changes: () => t("details.changes"),
    links: () => t("tools.links"),
    crew: () => t("tools.crew"),
    tasks: () => t("tools.plan"),
    files: () => t("workbench.files"),
    terminal: () => t("workbench.terminal"),
    side: () => t("workbench.sideChat"),
    context: () => meterTitle(thread),
    location: () => opensInEditor(thread) ? t("tools.openIn") : t("details.row.location"),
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
    side: () => "chat",
    context: () => "usage",
    location: () => {
      if (opensInEditor(thread)) return "code";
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
  return (
    <If when={used() !== null || left() !== null} else={
      <Icon name={toolIcon(props.kind, props.thread)} size={16} tone={props.tone} hoverTone={props.hover ? "1" : undefined} />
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
  return kind === "terminal" ? launcherBlocked("terminal") : null;
}

function openDirect(kind: Direct, thread: ThreadView) {
  const open: Record<Direct, () => void> = {
    files: () => openWorkbench("files"),
    terminal: () => void openRecentTerminal(thread),
    side: () => void openRecentSideChat(thread),
  };
  open[kind]();
}

export function press(kind: Tool, thread: ThreadView) {
  if (blockedReason(kind, thread)) return;
  if (isDirect(kind)) openDirect(kind, thread);
  else toolPanel.set(toolPanel() === kind ? null : kind);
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
      return lines && lines.insertions + lines.deletions > 0 ? <DiffCounts added={lines.insertions} removed={lines.deletions} /> : undefined;
    },
    links: () => status(state.links(), linkedNote(thread)),
    crew: () => status(state.crew(), state.crew().count === 1 ? t("tools.task") : t("tools.tasks", { count: state.crew().count })),
    tasks: () => plain(tasksNote(thread)),
    files: () => undefined,
    terminal: () => undefined,
    side: () => undefined,
    context: () => {
      const share = contextShare(thread);
      const speed = meterSpeed(thread);
      return plain([share === null ? undefined : percentText(share), speed ? formatSpeed(speed.last) : undefined].filter(Boolean).join(" · "));
    },
    location: () => {
      const editor = opensInEditor(thread) ? preferredEditorFor(thread) : undefined;
      return <Txt size="small" tone={isOnline(thread.envId) ? "3" : "warning"} lines={1} shrink>
        {editor ? editorLabel(editor.kind) : environmentLabel(thread)}
      </Txt>;
    },
  };
  return notes[kind]();
}

type ScrollMetrics = { content: number; view: number; offset: number };

export function scrollEdges() {
  const metrics = signal<ScrollMetrics>({ content: 0, view: 0, offset: 0 });
  const above = () => metrics().offset > 2;
  const below = () => metrics().content - metrics().view - metrics().offset > 2;
  return {
    style: () => {
      if (!above() && !below()) return undefined;
      const fade = Math.min(30, (FADE / Math.max(1, metrics().view)) * 100);
      const top = above() ? `transparent, black ${fade}%` : "black";
      const bottom = below() ? `black ${100 - fade}%, transparent` : "black";
      return { maskImage: `linear-gradient(to bottom, ${top}, ${bottom})` };
    },
    view: ({ bounds }: { bounds: Bounds }) => metrics.update((value) => ({ ...value, view: bounds.size.height })),
    content: ({ bounds }: { bounds: Bounds }) => metrics.update((value) => ({ ...value, content: bounds.size.height })),
    scroll: ({ offset, contentSize, size }: ScrollEvent) => metrics.set({ content: contentSize.height, view: size.height, offset: offset.y }),
  };
}

export function RailButton(props: {
  testID: string; label: string; hint?: string; active: boolean; disabled?: boolean; expanded?: boolean;
  tip: boolean; register: (view: ViewRef) => void; onPress: () => void; onLayout?: (y: number) => void; onLeave?: () => void;
  children: JSX.Element;
}) {
  return (
    <View role="button" ref={props.register} testID={props.testID}
      accessibilityLabel={props.label} accessibilityHint={props.hint}
      accessibilityState={{ disabled: props.disabled === true, expanded: props.expanded }}
      tooltip={props.tip ? <Tip label={props.label} placement="left" /> : undefined}
      class={`group relative shrink-0 items-center justify-center rounded-(--radius-row) transition-colors duration-100 ${focusRing}`}
      classList={{ "size-7": !isNarrow(), "size-11": isNarrow(), "bg-surface-3": props.active,
        "hover:bg-surface-2 active:bg-surface-3": !props.active, "opacity-40": props.disabled === true, "cursor-pointer": props.disabled !== true }}
      onLayout={({ bounds }) => props.onLayout?.(bounds.origin.y)}
      onMouseLeave={props.onLeave}
      onPress={props.onPress}>
      {props.children}
    </View>
  );
}
