import { ResultContext } from "../../ui/Result";
import { batch, computed, Overlay, Scroll, signal, View, windowSize, type Bounds, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { detailsRowVisible, dismissTools, setSectionOpen, temporaryExpanded, temporaryTools, toolPanel, toolsExpanded, type ToolPanel } from "../../shared/layout";
import { workbenchOpen } from "../../shared/panes";
import { shortcuts } from "../../shared/shortcuts";
import { isOnline, localOnline } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { tn } from "../../i18n/format";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { columnWidth, isNarrow } from "../../ui/layout";
import { ContextMenu } from "../../ui/Menu";
import { dialogShown } from "../../ui/Dialog";
import { Sheet } from "../../ui/Sheet";
import { TitleBarClearance } from "../../ui/TitleBar";
import { scrollEdges } from "../../ui/scrollEdges";
import { raised, type Tone } from "../../ui/styles";
import { Float, glide } from "../../ui/motion";
import { Txt } from "../../ui/Txt";
import { crewStatus } from "./AgentCrew";
import { ChangeCounts, changesNote } from "./ChangesSummary";
import { attentionNote } from "./DetailsParts";
import { loadEditors } from "./editors";
import { createGitControls, GitActionDialogs, ThreadGit } from "./GitActions";
import { linkedNote, linkAttention } from "./LinkedSummary";
import { environmentLabel } from "./OpenInSummary";
import { tasksNote } from "./TasksSummary";
import {
  Glyph, gitBadge, isDirect, Marker, press, quiet, RailButton, RowsMenu, SummaryContent, toolBadge, toolLabel, toolShown, toolStatus,
  crewShown, blockedReason, type Badge, type Tool, type ToolsState,
} from "./toolParts";
import { PANEL_WIDTH, ToolsPanel } from "./ToolsPanel";
import { morph, MORPH_MS } from "./morph";
import {
  collapseTools, detailsOpen, expandTools, railPinned, toggleDetails, toggleThreadWorkbench,
} from "./tools";
import { scrollbarTheme } from "../../ui/scrollbar";

const EDGE = 8;
const RAIL_WIDTH = 36;
const RAIL_HEADER = 30;
const CARD_GAP = 8;
const RIGHT_SLACK = 4;
const WINDOW_RESERVE = 70;

function cardNote(kind: ToolPanel, thread: ThreadView, crew: Badge & { count: number }) {
  const notes: Record<ToolPanel, () => string | undefined> = {
    changes: () => {
      const dirty = thread.gitStatus?.dirtyFiles ?? 0;
      const scope = changesNote(thread);
      return scope === t("details.uncommitted") && dirty > 0 ? [scope, tn("tools.files", dirty)].join(" · ") : scope;
    },
    links: () => linkedNote(thread),
    crew: () => attentionNote(crew, crew.count === 1 ? t("tools.task") : t("tools.tasks", { count: crew.count }))?.text,
    tasks: () => tasksNote(thread),
    context: () => undefined,
    location: () => environmentLabel(thread),
  };
  return notes[kind]();
}

function Card(props: { thread: ThreadView; kind: ToolPanel; crew: Badge & { count: number }; maxHeight: number; onSize: (height: number) => void }) {
  const edges = scrollEdges();
  return (
    <View testID="details-panel" class="min-h-0 overflow-hidden"
      classList={{ [`w-[276px] rounded-(--radius-card) shadow-lg ${raised}`]: !isNarrow() }}
      style={{ maxHeight: props.maxHeight }} onLayout={({ bounds }) => props.onSize(bounds.size.height)}>
      <View class="h-[38px] shrink-0 flex-row items-center gap-1.5 px-3">
        <Txt weight="semibold" lines={1}>{toolLabel(props.kind, props.thread)}</Txt>
        <View class="min-w-0 flex-1">
          <Txt testID={props.kind === "changes" ? "details-changes-scope" : undefined} size="small" tone="3" lines={1}>
            {cardNote(props.kind, props.thread, props.crew)}
          </Txt>
        </View>
        <If when={props.kind === "changes"}><ChangeCounts thread={props.thread} /></If>
      </View>
      <Scroll scrollbar={scrollbarTheme} smoothWheel testID="details-panel-scroll" bounces={edges.limit() > 0} class="min-h-0 shrink" contentClass="min-w-0" fadingEdgeLength={edges.fade()} onLayout={edges.view}>
        <View class="min-w-0" onLayout={edges.content}>
          <SummaryContent thread={props.thread} kind={props.kind} />
        </View>
      </Scroll>
    </View>
  );
}

function Separator() {
  return <View class="my-[3px] h-px w-4 shrink-0 self-center bg-line-1" />;
}

function ToolRail(props: {
  state: ToolsState; maxHeight: number; bare: boolean; close: () => void; place: (kind: Tool, y: number) => void;
}) {
  const thread = () => props.state.thread;
  const holding = signal<boolean | null>(null);
  const edges = scrollEdges();
  const showCrew = () => holding() ?? crewShown(props.state);
  const shown = (kind: ToolPanel) => kind === "crew" ? showCrew() : toolShown[kind](props.state);
  const top = () => shown("changes") || shown("links") || shown("crew") || shown("tasks");
  const info = () => shown("context") || shown("location");
  const button = (kind: Tool) => {
    const active = () => !isDirect(kind) && toolPanel() === kind;
    const blocked = () => blockedReason(kind, thread());
    const tone = (): Tone => {
      if (active()) return "1";
      return kind === "location" && !isOnline(thread().envId) ? "warning" : "3";
    };
    return (
      <RailButton testID={`details-${kind}`} label={[toolLabel(kind, thread()), toolStatus(kind, props.state)].filter(Boolean).join(" · ")}
        hint={blocked() ?? undefined} active={active()} disabled={!!blocked()} expanded={isDirect(kind) ? undefined : toolPanel() === kind}
        tip={toolPanel() === null} register={(view) => props.state.register(kind, view)}
        onLayout={(y) => props.place(kind, y + (isNarrow() ? 0 : RAIL_HEADER))}
        onPress={() => { if (kind !== "crew" || crewShown(props.state) || toolPanel() === "crew") press(kind, thread()); }}>
        <Glyph kind={kind} thread={thread()} tone={tone()} hover={!active()} />
        <Marker badge={toolBadge(kind, props.state)} testID={`details-${kind}-badge`} />
      </RailButton>
    );
  };
  const item = (kind: ToolPanel) => <If when={shown(kind)}>{button(kind)}</If>;
  return (
    <ContextMenu trigger={
      <View testID="details-card" class="overflow-hidden rounded-(--radius-card) border"
        classList={{ "w-9": !isNarrow(), "w-[52px]": isNarrow(), [`shadow-md ${raised}`]: !props.bare, "border-transparent": props.bare }}
        onTouchStartCapture={() => holding.set(crewShown(props.state))} onTouchEnd={() => holding.set(null)} onTouchCancel={() => holding.set(null)}
        style={{ maxHeight: props.maxHeight }}>
        <If when={!isNarrow()}><View class="shrink-0" style={{ height: RAIL_HEADER }} /></If>
        <Scroll smoothWheel testID="details-scroll" bounces={edges.limit() > 0} scrollbar={false} class="min-h-0 shrink" fadingEdgeLength={edges.fade()} onLayout={edges.view}>
          <View class="items-center gap-0.5 py-1" onLayout={edges.content}>
          <If when={!isNarrow()}><Separator /></If>
          {item("changes")}
          {item("links")}
          {item("crew")}
          {item("tasks")}
          <If when={top()}><Separator /></If>
          {button("files")}
          {button("terminal")}
          {button("browser")}
          {button("side")}
          <If when={info()}><Separator /></If>
          {item("context")}
          {item("location")}
          </View>
        </Scroll>
      </View>
    } onOpenChange={(open) => { if (open) props.close(); }}>
      <RowsMenu />
    </ContextMenu>
  );
}

export function WorkbenchToggle() {
  return (
    <IconButton icon={workbenchOpen() ? "workbench-on" : "workbench"}
      label={workbenchOpen() ? t("workbench.hide") : t("workbench.show")} tip={{ shortcut: shortcuts.workbench }}
      onPress={toggleThreadWorkbench} testID={workbenchOpen() ? "close-workbench" : "toggle-workbench"} />
  );
}

export function ThreadTools(props: { thread: ThreadView; width: number; workbenchToggle: boolean }) {
  const resultPane = ResultContext();
  watch(() => localOnline() && props.thread.threadId, (ready) => { if (ready) void loadEditors(); });
  const crew = computed(() => crewStatus(props.thread));
  const links = computed(() => linkAttention(props.thread));
  const git = createGitControls(() => props.thread);
  const online = () => isOnline(props.thread.envId);
  const height = () => Math.max(96, windowSize().height - WINDOW_RESERVE);
  const fits = () => (props.width - columnWidth) / 2 >= PANEL_WIDTH + EDGE * 2;
  const expanded = () => !isNarrow() && (temporaryExpanded() || (toolsExpanded() && fits()));
  const offsets = signal<Partial<Record<Tool, number>>>({});
  const cardHeights = signal<Partial<Record<ToolPanel, number>>>({});
  const refs = new Map<Tool, ViewRef>();
  const swapped = signal(false);
  const clearance = TitleBarClearance();
  let anchor: ViewRef | undefined;
  let summon: ViewRef | undefined;
  const state: ToolsState = {
    get thread() { return props.thread; },
    crew: () => online() ? crew() : { ...crew(), ...quiet },
    links: () => online() ? links() : quiet,
    git,
    register: (kind, view) => refs.set(kind, view),
  };
  const alert = (): Badge | undefined => {
    if (detailsOpen() || !online()) return undefined;
    const changes = detailsRowVisible("changes") ? gitBadge(state) : undefined;
    return {
      waiting: crew().waiting + links().waiting,
      failed: crew().failed || links().failed || changes?.failed === true,
      running: false,
      ready: changes?.ready === true,
    };
  };
  let summoned = false;
  const arrives = () => {
    const hit = summoned;
    summoned = false;
    return hit;
  };
  const attention = (): ToolPanel[] => {
    const kinds: ToolPanel[] = [];
    if (detailsRowVisible("subagents") && (state.crew().waiting || state.crew().failed)) kinds.push("crew");
    if (toolShown.links(state) && (state.links().waiting || state.links().failed)) kinds.push("links");
    return kinds;
  };
  watch(() => expanded() ? toolPanel() : null, (kind) => {
    if (!kind) return;
    setSectionOpen(kind, true);
    toolPanel.set(null);
  });
  const togglePanel = () => batch(() => {
    swapped.set(true);
    if (expanded()) return collapseTools();
    const carried = toolPanel();
    expandTools(fits() && !temporaryTools(), carried ? [carried, ...attention()] : attention());
  });
  const summonRail = () => {
    summoned = !detailsOpen();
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
  const cards = () => {
    const kind = card();
    return kind ? [kind] : [];
  };
  const railHeight = signal(0);
  const stage = morph(() => expanded() ? "panel" : "rail", () => railHeight() > 0);
  const surface = glide(stage.shape, undefined, MORPH_MS);
  const toolsBounds = signal<Bounds | null>(null);
  const cardTop = (kind: ToolPanel) => {
    const y = offsets()[kind];
    if (y === undefined) return 0;
    return Math.max(0, Math.min(y - 4, height() - (cardHeights()[kind] ?? 0)));
  };
  const place = (kind: Tool, y: number) => {
    if (offsets()[kind] !== y) offsets.update((all) => ({ ...all, [kind]: y }));
  };
  const cardAnchor = (kind: ToolPanel): Bounds | undefined => {
    const bounds = toolsBounds();
    return bounds ? {
      origin: { x: bounds.origin.x + bounds.size.width - RAIL_WIDTH, y: bounds.origin.y + cardTop(kind) },
      size: { width: RAIL_WIDTH, height: 1 },
    } : undefined;
  };
  const panel = (kind: ToolPanel) => (
    <Card thread={props.thread} kind={kind} crew={state.crew()} maxHeight={isNarrow() ? windowSize().height * 0.68 : height()}
      onSize={(size) => cardHeights.update((all) => all[kind] === size ? all : { ...all, [kind]: size })} />
  );
  return (
    <View ref={(view) => { anchor = view; }} class="shrink-0 flex-row items-center gap-1"
      style={{ marginRight: -RIGHT_SLACK - clearance.right(), paddingRight: RIGHT_SLACK + clearance.right() }}>
      <GitActionDialogs controls={git} />
      <If when={!railPinned()}>
        <View class="relative">
          <IconButton icon="details" label={detailsOpen() ? t("details.hide") : t("details.show")} buttonRef={(view) => { summon = view; }}
            tip={{ shortcut: shortcuts.details }} selected={detailsOpen()} onPress={summonRail} testID="toggle-details" />
          <Marker badge={alert()} testID="details-alert" />
        </View>
      </If>
      <If when={props.workbenchToggle}>
        <WorkbenchToggle />
      </If>
      <If when={detailsOpen() && !resultPane?.reading()}>
        <Overlay anchor={anchor} placement="bottom" align="end" offset={14} margin={EDGE} style={{ pointerEvents: "box-none" }}
          onPosition={({ bounds }) => toolsBounds.set(bounds)}
          onPressOutside={dismissible() && !dialogShown() ? dismissTools : undefined}
          onCancel={dismissible() || toolPanel() ? cancel : undefined}>
          <ThreadGit.Provider value={git}>
            <Float enter={arrives()} pressThrough>
              <View testID="tools-stage" class="items-end"
                style={{ pointerEvents: "box-none", ...(stage.shows("panel") ? { width: PANEL_WIDTH, height: height() } : {}) }}>
                <If when={stage.shows("panel")}>
                  <View ref={surface} testID="tools-surface" class={`overflow-hidden rounded-(--radius-card) shadow-md ${raised}`}
                    style={stage.shape() === "panel" ? { width: PANEL_WIDTH, maxHeight: height() } : { width: RAIL_WIDTH, height: railHeight() }}>
                    <View disabled={!expanded()} accessibilityElementsHidden={!expanded()} style={{ width: PANEL_WIDTH - 2 }}
                      classList={{ "absolute right-0 top-0": stage.shape() === "rail", "opacity-0 pointer-events-none": !expanded() }}>
                      <ToolsPanel state={state} maxHeight={height() - 2} />
                    </View>
                  </View>
                </If>
                <If when={stage.shows("rail")}>
                  <View disabled={expanded()} accessibilityElementsHidden={expanded()}
                    classList={{ "absolute right-0 top-0": stage.busy(), "opacity-0 pointer-events-none": expanded() }}
                    onLayout={({ bounds }) => railHeight.set(bounds.size.height)}>
                    <ToolRail state={state} maxHeight={height()} bare={stage.busy()} close={() => toolPanel.set(null)} place={place} />
                  </View>
                </If>
                <If when={!isNarrow()}>
                  <View class="absolute right-1 top-[5px]">
                    <ContextMenu trigger={
                      <RailButton testID={expanded() ? "tools-collapse" : "tools-expand"} label={expanded() ? t("tools.collapse") : t("tools.expand")}
                        active={false} tip={toolPanel() === null && !swapped()} expanded={expanded()} onPress={togglePanel} onLeave={() => swapped.set(false)}>
                        <Icon name={expanded() ? "rail-collapse" : "rail-expand"} size={16} tone="3" hoverTone="1" />
                      </RailButton>
                    } onOpenChange={(open) => { if (open) toolPanel.set(null); }}>
                      <RowsMenu />
                    </ContextMenu>
                  </View>
                </If>
              </View>
            </Float>
            <Each of={cards()} key={(kind) => kind}>
              {(kind) => (
                <If when={!isNarrow()} else={
                  <Sheet open label={toolLabel(kind(), props.thread)} onOpenChange={(open) => { if (!open) toolPanel.set(null); }}>{panel(kind())}</Sheet>
                }>
                  <If when={cardAnchor(kind())}>
                    {(at) => (
                      <Overlay anchor={at()} placement="left" align="start" offset={CARD_GAP} margin={EDGE}>
                        <Float enter>{panel(kind())}</Float>
                      </Overlay>
                    )}
                  </If>
                </If>
              )}
            </Each>
          </ThreadGit.Provider>
        </Overlay>
      </If>
    </View>
  );
}
