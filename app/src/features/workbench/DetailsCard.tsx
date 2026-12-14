import { batch, computed, Overlay, Scroll, signal, untracked, View, windowSize, type Bounds, type JSX, type ScrollEvent, type Signal, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import {
  detailsRowVisible, dismissTools, resetDetailsRows, setDetailsRowVisible, temporaryExpanded, temporaryTools, toolPanel, toolsExpanded,
  type DetailsRow, type ToolPanel,
} from "../../shared/layout";
import { workspaceName } from "../../shared/names";
import { openWorkbench, workbenchOpen } from "../../shared/panes";
import { shortcuts } from "../../shared/shortcuts";
import { isOnline, LOCAL, localOnline, projectOf } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { UsageRing } from "../../ui/ContextBar";
import { DiffCounts } from "../../shared/DiffCounts";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { IconButton } from "../../ui/IconButton";
import { columnWidth, isNarrow } from "../../ui/layout";
import { ContextMenu, MenuItem, MenuSeparator } from "../../ui/Menu";
import { Sheet } from "../../ui/Sheet";
import { focusRing, raised, type Tone } from "../../ui/styles";
import { Tip } from "../../ui/Tip";
import { Chevron, Float, linger, moving, retain, Reveal } from "../../ui/motion";
import { Txt } from "../../ui/Txt";
import { canOpenSideChat, launcherBlocked, openRecentSideChat, openRecentTerminal } from "./actions";
import { CrewSummary, crewStatus } from "./AgentCrew";
import { ChangesSummary, changeLines, changesNote } from "./ChangesSummary";
import { contextPercent, contextUsage } from "./context";
import { contextNote, ContextSummary, percentText } from "./ContextRow";
import { attentionNote, SummaryPlacement, type AttentionBadge } from "./DetailsParts";
import { tn } from "../../i18n/format";
import { editorLabel, loadEditors, preferredEditorFor } from "./editors";
import { linkedNote, LinkedSummary, linkAttention } from "./LinkedSummary";
import { branchOf, environmentLabel, OpenInSummary, opensInEditor } from "./OpenInSummary";
import {
  collapseTools, detailsOpen, expandable, expandSummary, expandTools, linksVisible, railPinned, toggleDetails, toggleThreadWorkbench,
} from "./tools";

type Direct = "files" | "terminal" | "side";
type Tool = ToolPanel | Direct;
type Badge = AttentionBadge;

const PANEL_WIDTH = 300;
const EDGE = 8;
const BESIDE_RAIL = 44;
const FADE = 24;
const quiet: Badge = { waiting: 0, failed: false, running: false };

const isDirect = (kind: Tool): kind is Direct => kind === "files" || kind === "terminal" || kind === "side";

function toolLabel(kind: Tool, thread: ThreadView): string {
  const labels: Record<Tool, () => string> = {
    changes: () => t("details.changes"),
    links: () => t("tools.links"),
    crew: () => t("tools.crew"),
    files: () => t("workbench.files"),
    terminal: () => t("workbench.terminal"),
    side: () => t("workbench.sideChat"),
    context: () => t("details.context"),
    location: () => opensInEditor(thread) ? t("tools.openIn") : t("details.row.location"),
  };
  return labels[kind]();
}

function toolIcon(kind: Tool, thread: ThreadView): IconName {
  const icons: Record<Tool, () => IconName> = {
    changes: () => "diff",
    links: () => "pull-request",
    crew: () => "subagents",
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
  git: () => t("git.action.label"),
  subagents: () => t("tools.crew"),
  context: () => t("details.context"),
};

function RowsMenu() {
  return (
    <>
      <Each of={(Object.keys(rowLabels) as DetailsRow[]).filter((row) => row !== "git")}>
        {(row) => <MenuItem label={rowLabels[row()]()} checkable checked={detailsRowVisible(row())} closeOnSelect={false}
          onSelect={() => { toolPanel.set(null); setDetailsRowVisible(row(), !detailsRowVisible(row())); }} />}
      </Each>
      <MenuSeparator />
      <MenuItem label={t("details.resetRows")} onSelect={resetDetailsRows} />
      <MenuItem label={t("details.hide")} testID="details-hide" onSelect={toggleDetails} />
    </>
  );
}

const badgeText = (badge?: Badge) => badge ? attentionNote(badge)?.text : undefined;

function Marker(props: { badge?: Badge; testID: string }) {
  return (
    <If when={props.badge}>
      {(status) => (
        <If when={status().waiting} else={
          <If when={status().failed || status().running}>
            <View testID={props.testID} class="absolute right-0.5 top-0.5 size-2 rounded-full border border-raised"
              classList={{ "bg-destructive": status().failed, "bg-focus": !status().failed }} />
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

function Glyph(props: { kind: Tool; thread: ThreadView; tone: Tone; hover: boolean }) {
  return (
    <If when={props.kind === "context" && contextUsage()?.max} else={
      <Icon name={toolIcon(props.kind, props.thread)} size={16} tone={props.tone} hoverTone={props.hover ? "1" : undefined} />
    }>
      <UsageRing percent={contextPercent(contextUsage())} identity={props.thread.threadId} toolbar />
    </If>
  );
}

function SummaryContent(props: { thread: ThreadView; kind: ToolPanel }) {
  return (
    <>
      <If when={!isOnline(props.thread.envId) && props.kind !== "location"}>
        <View class="px-3 pb-1.5"><Txt tone="warning" size="small">{t("tools.cached")}</Txt></View>
      </If>
      <If when={props.kind === "changes"}><ChangesSummary thread={props.thread} /></If>
      <If when={props.kind === "links"}><LinkedSummary thread={props.thread} /></If>
      <If when={props.kind === "crew"}><CrewSummary thread={props.thread} /></If>
      <If when={props.kind === "context"}><ContextSummary thread={props.thread} /></If>
      <If when={props.kind === "location"}><OpenInSummary thread={props.thread} /></If>
    </>
  );
}

function cardNote(kind: ToolPanel, thread: ThreadView, crew: Badge & { count: number }) {
  const notes: Record<ToolPanel, () => string | undefined> = {
    changes: () => {
      const dirty = thread.gitStatus?.dirtyFiles ?? 0;
      const scope = changesNote(thread);
      return scope === t("details.uncommitted") && dirty > 0 ? [scope, tn("tools.files", dirty)].join(" · ") : scope;
    },
    links: () => linkedNote(thread),
    crew: () => attentionNote(crew, crew.count === 1 ? t("tools.task") : t("tools.tasks", { count: crew.count }))?.text,
    context: () => contextNote(thread),
    location: () => environmentLabel(thread),
  };
  return notes[kind]();
}

function Card(props: { thread: ThreadView; kind: ToolPanel; crew: Badge & { count: number }; maxHeight: number; onSize: (height: number) => void }) {
  return (
    <View testID="details-panel" class="min-h-0 overflow-hidden"
      classList={{ [`w-[276px] rounded-xl shadow-lg ${raised}`]: !isNarrow() }}
      style={{ maxHeight: props.maxHeight }} onLayout={({ bounds }) => props.onSize(bounds.size.height)}>
      <View class="h-[38px] shrink-0 flex-row items-center gap-1.5 pl-3 pr-1.5">
        <Txt weight="semibold" lines={1}>{toolLabel(props.kind, props.thread)}</Txt>
        <View class="min-w-0 flex-1">
          <Txt testID={props.kind === "changes" ? "details-changes-scope" : undefined} size="small" tone="3" lines={1}>
            {cardNote(props.kind, props.thread, props.crew)}
          </Txt>
        </View>
        <If when={expandable(props.kind) ? props.kind : undefined}>
          {(kind) => <IconButton icon="maximize" size={24} iconSize={14} label={t("tools.open")} testID="details-expand"
            onPress={() => expandSummary(kind())} />}
        </If>
      </View>
      <Scroll class="min-h-0 shrink" contentClass="min-w-0">
        <SummaryContent thread={props.thread} kind={props.kind} />
      </Scroll>
    </View>
  );
}

type ToolsState = {
  thread: ThreadView;
  crew: () => Badge & { count: number };
  links: () => Badge;
  register: (kind: Tool | "expand", view: ViewRef) => void;
  swapped: Signal<boolean>;
};

function blockedReason(kind: Tool, thread: ThreadView) {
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

function press(kind: Tool, thread: ThreadView) {
  if (blockedReason(kind, thread)) return;
  if (isDirect(kind)) openDirect(kind, thread);
  else toolPanel.set(toolPanel() === kind ? null : kind);
}

function toolBadge(kind: Tool, state: ToolsState): Badge | undefined {
  if (kind === "crew") return state.crew();
  return kind === "links" ? state.links() : undefined;
}

type ScrollMetrics = { content: number; view: number; offset: number };

function scrollEdges() {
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

function Separator() {
  return <View class="my-[3px] h-px w-4 shrink-0 self-center bg-line-1" />;
}

function RailButton(props: {
  testID: string; label: string; hint?: string; active: boolean; disabled?: boolean; expanded?: boolean;
  tip: boolean; register: (view: ViewRef) => void; onPress: () => void; onLayout?: (y: number) => void; onLeave?: () => void;
  children: JSX.Element;
}) {
  return (
    <View role="button" ref={props.register} testID={props.testID}
      accessibilityLabel={props.label} accessibilityHint={props.hint}
      accessibilityState={{ disabled: props.disabled === true, expanded: props.expanded }}
      tooltip={props.tip ? <Tip label={props.label} placement="left" /> : undefined}
      class={`group relative shrink-0 items-center justify-center rounded-[7px] transition-colors duration-100 ${focusRing}`}
      classList={{ "size-7": !isNarrow(), "size-11": isNarrow(), "bg-surface-3": props.active,
        "hover:bg-surface-2 active:bg-surface-3": !props.active, "opacity-40": props.disabled === true, "cursor-pointer": props.disabled !== true }}
      onLayout={({ bounds }) => props.onLayout?.(bounds.origin.y)}
      onMouseLeave={props.onLeave}
      onPress={props.onPress}>
      {props.children}
    </View>
  );
}

function ToolRail(props: {
  state: ToolsState; maxHeight: number; expand: () => void; close: () => void; place: (kind: Tool, y: number) => void;
}) {
  const thread = () => props.state.thread;
  const holding = signal<boolean | null>(null);
  const edges = scrollEdges();
  const crewVisible = () => detailsRowVisible("subagents") && props.state.crew().count > 0;
  const showCrew = () => holding() ?? crewVisible();
  const top = () => detailsRowVisible("changes") || linksVisible() || showCrew();
  const button = (kind: Tool) => {
    const active = () => !isDirect(kind) && toolPanel() === kind;
    const blocked = () => blockedReason(kind, thread());
    const tone = (): Tone => {
      if (active()) return "1";
      return kind === "location" && !isOnline(thread().envId) ? "warning" : "3";
    };
    const label = () => toolLabel(kind, thread());
    return (
      <RailButton testID={`details-${kind}`} label={[label(), badgeText(toolBadge(kind, props.state))].filter(Boolean).join(" · ")}
        hint={blocked() ?? undefined} active={active()} disabled={!!blocked()} expanded={isDirect(kind) ? undefined : toolPanel() === kind}
        tip={toolPanel() === null} register={(view) => props.state.register(kind, view)}
        onLayout={(y) => props.place(kind, y)}
        onPress={() => { if (kind !== "crew" || crewVisible() || toolPanel() === "crew") press(kind, thread()); }}>
        <Glyph kind={kind} thread={thread()} tone={tone()} hover={!active()} />
        <Marker badge={toolBadge(kind, props.state)} testID={`details-${kind}-badge`} />
      </RailButton>
    );
  };
  return (
    <ContextMenu trigger={
      <View testID="details-card" class={`overflow-hidden rounded-[11px] shadow-md ${raised}`}
        classList={{ "w-9": !isNarrow(), "w-[52px]": isNarrow() }}
        onTouchStartCapture={() => holding.set(crewVisible())} onTouchEnd={() => holding.set(null)} onTouchCancel={() => holding.set(null)}
        style={{ maxHeight: props.maxHeight }}>
        <Scroll testID="details-scroll" scrollbar={false} class="min-h-0 shrink" style={edges.style()} onLayout={edges.view} onScroll={edges.scroll}>
          <View class="items-center gap-0.5 py-1" onLayout={edges.content}>
          <If when={!isNarrow()}>
            <RailButton testID="tools-expand" label={t("tools.expand")} active={false} tip={toolPanel() === null && !props.state.swapped()}
              register={(view) => props.state.register("expand", view)} onPress={props.expand} onLeave={() => props.state.swapped.set(false)}>
              <Icon name="rail-expand" size={16} tone="3" hoverTone="1" />
            </RailButton>
            <Separator />
          </If>
          <If when={detailsRowVisible("changes")}>{button("changes")}</If>
          <If when={linksVisible()}>{button("links")}</If>
          <If when={showCrew()}>{button("crew")}</If>
          <If when={top()}><Separator /></If>
          {button("files")}
          {button("terminal")}
          {button("side")}
          <If when={detailsRowVisible("context") || detailsRowVisible("location")}><Separator /></If>
          <If when={detailsRowVisible("context")}>{button("context")}</If>
          <If when={detailsRowVisible("location")}>{button("location")}</If>
          </View>
        </Scroll>
      </View>
    } onOpenChange={(open) => { if (open) props.close(); }}>
      <RowsMenu />
    </ContextMenu>
  );
}

function rowNote(kind: Tool, state: ToolsState): JSX.Element {
  const thread = state.thread;
  const status = (badge: Badge, fallback?: string) => {
    const note = attentionNote(badge, fallback);
    return note ? <Txt size="small" tone={note.tone} lines={1} shrink>{note.text}</Txt> : undefined;
  };
  const notes: Record<Tool, () => JSX.Element> = {
    changes: () => {
      const lines = changeLines(thread);
      return lines && lines.insertions + lines.deletions > 0 ? <DiffCounts added={lines.insertions} removed={lines.deletions} /> : undefined;
    },
    links: () => status(state.links(), linkedNote(thread)),
    crew: () => status(state.crew(), state.crew().count === 1 ? t("tools.task") : t("tools.tasks", { count: state.crew().count })),
    files: () => undefined,
    terminal: () => undefined,
    side: () => undefined,
    context: () => {
      const percent = contextPercent(contextUsage());
      return percent === null ? undefined : <Txt size="small" tone="3" tabular>{percentText(percent / 100)}</Txt>;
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

function PanelRow(props: { kind: Tool; state: ToolsState }) {
  const thread = () => props.state.thread;
  const open = () => !isDirect(props.kind) && toolPanel() === props.kind;
  const blocked = () => blockedReason(props.kind, thread());
  return (
    <View role="button" ref={(view) => props.state.register(props.kind, view)} testID={`tools-row-${props.kind}`}
      accessibilityLabel={toolLabel(props.kind, thread())} accessibilityHint={blocked() ?? undefined}
      accessibilityState={{ disabled: !!blocked(), expanded: isDirect(props.kind) ? undefined : open() }}
      class={`group h-[30px] shrink-0 flex-row items-center gap-[9px] rounded-[7px] px-2 transition-colors duration-100 ${focusRing}`}
      classList={{ "hover:bg-surface-2": !open(), "opacity-40": !!blocked(), "cursor-pointer": !blocked() }}
      onPress={() => press(props.kind, thread())}>
      <Glyph kind={props.kind} thread={thread()} tone="3" hover={false} />
      <Txt grow lines={1}>{toolLabel(props.kind, thread())}</Txt>
      {() => rowNote(props.kind, props.state)}
      <View class="w-3.5 shrink-0 items-center">
        <If when={!isDirect(props.kind)}>
          <Chevron open={open()} size={14} tone="4" />
        </If>
      </View>
    </View>
  );
}

function PanelItem(props: { kind: Tool; state: ToolsState }) {
  const summary = () => isDirect(props.kind) ? undefined : props.kind;
  const open = () => summary() !== undefined && toolPanel() === props.kind;
  let reach: ViewRef | undefined;
  const reveal = pending();
  watch(open, (shown) => {
    if (shown) reveal.frame(() => reach?.reveal({ vertical: "nearest", animated: untracked(moving) }));
  });
  return (
    <View class="shrink-0 rounded-[9px] transition-colors duration-150" classList={{ "bg-surface-1": open() }}>
      <View ref={(view) => { reach = view; }} class="pointer-events-none absolute left-0 w-px" style={{ top: -FADE, bottom: -FADE }} />
      <PanelRow kind={props.kind} state={props.state} />
      <If when={summary()}>
        {(kind) => (
          <Reveal open={open()} animate content={
            <View testID={`tools-open-${kind()}`}>
              <SummaryPlacement.Provider value="inline">
                <SummaryContent thread={props.state.thread} kind={kind()} />
              </SummaryPlacement.Provider>
            </View>
          } />
        )}
      </If>
    </View>
  );
}

function PanelDivider() {
  return <View class="mx-2 my-1 h-px shrink-0 bg-line-1" />;
}

function ToolsPanel(props: { state: ToolsState; maxHeight: number; collapse: () => void }) {
  const thread = () => props.state.thread;
  const crewVisible = () => detailsRowVisible("subagents") && props.state.crew().count > 0;
  const top = () => detailsRowVisible("changes") || linksVisible() || crewVisible();
  const edges = scrollEdges();
  const heading = () => {
    const branch = branchOf(thread());
    return branch ? t("tools.onBranch", { branch }) : workspaceName(projectOf(thread()));
  };
  return (
    <ContextMenu trigger={
      <View testID="tools-panel" class={`overflow-hidden rounded-[11px] shadow-md ${raised}`}
        style={{ width: PANEL_WIDTH, maxHeight: props.maxHeight }}>
        <View class="h-[37px] shrink-0 flex-row items-center gap-2 pb-[5px] pl-3 pr-[3px] pt-1">
          <Icon name="branch" size={14} tone="3" />
          <View class="min-w-0 flex-1"><Txt size="small" tone="3" lines={1} middle>{heading()}</Txt></View>
          <RailButton testID="tools-collapse" label={t("tools.collapse")} active={false} tip={!props.state.swapped()}
            register={(view) => props.state.register("expand", view)} onPress={props.collapse} onLeave={() => props.state.swapped.set(false)}>
            <Icon name="rail-collapse" size={16} tone="3" hoverTone="1" />
          </RailButton>
        </View>
        <Scroll testID="tools-scroll" class="min-h-0 shrink" contentClass="px-1 pb-1" style={edges.style()} onLayout={edges.view} onScroll={edges.scroll}>
          <View onLayout={edges.content}>
          <If when={detailsRowVisible("changes")}><PanelItem kind="changes" state={props.state} /></If>
          <If when={linksVisible()}><PanelItem kind="links" state={props.state} /></If>
          <If when={crewVisible()}><PanelItem kind="crew" state={props.state} /></If>
          <If when={top()}><PanelDivider /></If>
          <PanelItem kind="files" state={props.state} />
          <PanelItem kind="terminal" state={props.state} />
          <PanelItem kind="side" state={props.state} />
          <If when={detailsRowVisible("context") || detailsRowVisible("location")}><PanelDivider /></If>
          <If when={detailsRowVisible("context")}><PanelItem kind="context" state={props.state} /></If>
          <If when={detailsRowVisible("location")}><PanelItem kind="location" state={props.state} /></If>
          </View>
        </Scroll>
      </View>
    }>
      <RowsMenu />
    </ContextMenu>
  );
}

export function ThreadTools(props: { thread: ThreadView; width: number; availableHeight?: number }) {
  watch(localOnline, (online) => { if (online) void loadEditors(); });
  const crew = computed(() => crewStatus(props.thread));
  const links = computed(() => linkAttention(props.thread));
  const online = () => isOnline(props.thread.envId);
  const combined = () => ({ waiting: crew().waiting + links().waiting, failed: crew().failed || links().failed, running: false });
  const alert = () => !detailsOpen() && online() ? combined() : undefined;
  const height = () => Math.max(96, Math.min(windowSize().height - 70, (props.availableHeight ?? windowSize().height) - 66));
  const fits = () => (props.width - columnWidth) / 2 >= PANEL_WIDTH + EDGE * 2;
  const expanded = () => !isNarrow() && (temporaryExpanded() || (toolsExpanded() && fits()));
  const offsets = signal<Partial<Record<Tool, number>>>({});
  const cardHeights = signal<Partial<Record<ToolPanel, number>>>({});
  const refs = new Map<Tool | "expand", ViewRef>();
  let anchor: ViewRef | undefined;
  let summon: ViewRef | undefined;
  const state: ToolsState = {
    get thread() { return props.thread; },
    crew: () => online() ? crew() : { ...crew(), ...quiet },
    links: () => online() ? links() : quiet,
    register: (kind, view) => refs.set(kind, view),
    swapped: signal(false),
  };
  let arriving: "rail" | "panel" | null = null;
  const arrives = (kind: "rail" | "panel") => {
    const hit = arriving === kind;
    if (hit) arriving = null;
    return hit;
  };
  const attention = (): ToolPanel | null => {
    if (detailsRowVisible("subagents") && (state.crew().waiting || state.crew().failed)) return "crew";
    if (linksVisible() && (state.links().waiting || state.links().failed)) return "links";
    return null;
  };
  const expand = () => {
    arriving = "panel";
    batch(() => {
      state.swapped.set(true);
      expandTools(fits() && !temporaryTools(), attention());
    });
  };
  const collapse = () => {
    arriving = "rail";
    batch(() => {
      state.swapped.set(true);
      collapseTools();
    });
    refs.get("expand")?.focus();
  };
  const summonRail = () => {
    if (!detailsOpen()) arriving = "rail";
    toggleDetails();
  };
  const card = () => expanded() ? null : toolPanel();
  const dismissible = () => temporaryTools() || temporaryExpanded() || card() !== null;
  const cancel = () => {
    const kind = toolPanel();
    if (kind && !expanded()) {
      toolPanel.set(null);
      refs.get(kind)?.focus();
    } else if (temporaryTools() || temporaryExpanded()) {
      dismissTools();
      summon?.focus();
    } else toolPanel.set(null);
  };
  const cards = retain(() => {
    const kind = card();
    return kind ? [kind] : [];
  }, (kind) => kind);
  const overlay = linger(() => detailsOpen() ? true : null);
  const modes = retain(() => [expanded() ? "panel" : "rail"], (mode) => mode);
  const cardTop = (kind: ToolPanel) => {
    const y = offsets()[kind];
    if (y === undefined) return 0;
    return Math.max(0, Math.min(y - 4, height() - (cardHeights()[kind] ?? 0)));
  };
  const place = (kind: Tool, y: number) => {
    if (offsets()[kind] !== y) offsets.update((all) => ({ ...all, [kind]: y }));
  };
  const panel = (kind: ToolPanel) => (
    <Card thread={props.thread} kind={kind} crew={state.crew()} maxHeight={isNarrow() ? windowSize().height * 0.68 : height()}
      onSize={(size) => cardHeights.update((all) => all[kind] === size ? all : { ...all, [kind]: size })} />
  );
  return (
    <View ref={(view) => { anchor = view; }} class="-mr-1 shrink-0 flex-row items-center gap-1 pr-1">
      <If when={!railPinned()}>
        <View class="relative">
          <IconButton icon="details" label={detailsOpen() ? t("details.hide") : t("details.show")} buttonRef={(view) => { summon = view; }}
            tip={{ shortcut: shortcuts.details }} selected={detailsOpen()} onPress={summonRail} testID="toggle-details" />
          <Marker badge={alert()} testID="details-alert" />
        </View>
      </If>
      <IconButton icon={workbenchOpen() ? "workbench-on" : "workbench"}
        label={workbenchOpen() ? t("workbench.hide") : t("workbench.show")} tip={{ shortcut: shortcuts.workbench }}
        onPress={toggleThreadWorkbench} testID={workbenchOpen() ? "close-workbench" : "toggle-workbench"} />
      <If when={overlay.shown()}>
        <Overlay anchor={anchor} placement="bottom" align="end" offset={14} margin={EDGE}
          class="flex-row items-start"
          onPressOutside={dismissible() ? dismissTools : undefined}
          onCancel={dismissible() || toolPanel() ? cancel : undefined}>
          <Each of={modes()} key={(mode) => mode.item}>
            {(mode) => (
              <View class="flex-row items-start gap-2" classList={{ "absolute right-0 top-0": mode().leaving }}
                style={mode().leaving ? { pointerEvents: "none" } : undefined} accessibilityElementsHidden={mode().leaving}>
                <If when={mode().item === "panel"} else={
                  <>
                    <Each of={cards()} key={(entry) => entry.item}>
                      {(entry) => (
                        <If when={!isNarrow()} else={
                          <Sheet open label={toolLabel(entry().item, props.thread)} onOpenChange={(open) => { if (!open) toolPanel.set(null); }}>{panel(entry().item)}</Sheet>
                        }>
                          <View classList={{ absolute: entry().leaving }} accessibilityElementsHidden={entry().leaving}
                            style={entry().leaving
                              ? { top: cardTop(entry().item), right: BESIDE_RAIL, pointerEvents: "none" }
                              : { marginTop: cardTop(entry().item) }}>
                            <Float enter leaving={entry().leaving || overlay.leaving()}>{panel(entry().item)}</Float>
                          </View>
                        </If>
                      )}
                    </Each>
                    <Float enter={arrives("rail")} leaving={overlay.leaving() || mode().leaving}>
                      <ToolRail state={state} maxHeight={height()} expand={expand} close={() => toolPanel.set(null)} place={place} />
                    </Float>
                  </>
                }>
                  <Float enter={arrives("panel")} leaving={overlay.leaving() || mode().leaving}>
                    <ToolsPanel state={state} maxHeight={height()} collapse={collapse} />
                  </Float>
                </If>
              </View>
            )}
          </Each>
        </Overlay>
      </If>
    </View>
  );
}
