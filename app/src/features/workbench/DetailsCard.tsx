import { nativeBrowser } from "../../store/browser";
import { corner } from "../../ui/control";
import { ResultContext } from "../../ui/Result";
import { batch, cleanup, computed, Overlay, Scroll, signal, View, windowSize, type Bounds, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { detailsRowVisible, dismissTools, setSectionOpen, temporaryExpanded, temporaryTools, toolPanel, type ToolPanel } from "../../shared/layout";
import { workbenchOpen } from "../../shared/panes";
import { shortcuts } from "../../shared/shortcuts";
import { isOnline, localOnline } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { isNarrow, panelWidths } from "../../ui/layout";
import { ContextMenu } from "../../ui/Menu";
import { dialogShown } from "../../ui/Dialog";
import { Sheet } from "../../ui/Sheet";
import { SideVeil } from "../../ui/SideVeil";
import { TitleBarClearance, titleBarHeight } from "../../ui/TitleBar";
import { scrollEdges } from "../../ui/scrollEdges";
import { floating, type Tone, cardInset } from "../../ui/styles";
import { Float } from "../../ui/motion";
import { Txt } from "../../ui/Txt";
import { shelfHeight } from "../composer/ComposerShelf";
import { cancelReviewConfirmation } from "../forge/confirmation";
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
import { TOOLS_WIDTH, ToolsPanel } from "./ToolsPanel";
import {
  collapseTools, detailsOpen, expandTools, railPinned, toggleDetails, toggleThreadWorkbench,
  panelCovers, panelDocks, panelExpanded,
} from "./tools";
import { scrollbarTheme } from "../../ui/scrollbar";

const EDGE = 8;
const RAIL_WIDTH = 28;
const RAIL_HEADER = 28;
const CARD_GAP = 8;
const WINDOW_RESERVE = 70;
const STAGE_TOP = 8;
const PANEL_TOP = 4;

function cardNote(kind: ToolPanel, thread: ThreadView, crew: Badge & { count: number }) {
  const notes: Record<ToolPanel, () => string | undefined> = {
    changes: () => changesNote(thread),
    links: () => linkedNote(thread),
    crew: () => attentionNote(crew, crew.count === 1 ? t("tools.task") : t("tools.tasks", { count: crew.count }))?.text,
    tasks: () => tasksNote(thread),
    context: () => undefined,
    location: () => environmentLabel(thread),
  };
  return notes[kind]();
}

function Card(props: { thread: ThreadView; kind: ToolPanel; crew: Badge & { count: number }; maxHeight: number; onSize: (height: number) => void; onFocusWithin: (within: boolean) => void }) {
  const edges = scrollEdges();
  const head = () => props.kind !== "links" || !detailsRowVisible("pr") || props.thread.pullRequests.length === 0;
  cleanup(() => props.onFocusWithin(false));
  return (
    <View testID="details-panel" class="min-h-0 overflow-hidden"
      onFocusIn={() => props.onFocusWithin(true)} onFocusOut={() => props.onFocusWithin(false)}
      classList={{ [`shadow-lg ${corner.card} ${floating}`]: !isNarrow() }}
      style={{ width: isNarrow() ? undefined : panelWidths.medium, maxHeight: props.maxHeight }} onLayout={({ bounds }) => props.onSize(bounds.size.height)}>
      <If when={head()} else={<View class={cardInset.top} />}>
        <View class={cardInset.head}>
          <Txt weight="semibold" lines={1}>{toolLabel(props.kind, props.thread)}</Txt>
          <View class="min-w-0 flex-1">
            <Txt testID={props.kind === "changes" ? "details-changes-scope" : undefined} size="small" tone="3" lines={1}>
              {cardNote(props.kind, props.thread, props.crew)}
            </Txt>
          </View>
          <If when={props.kind === "changes"}><ChangeCounts thread={props.thread} small /></If>
        </View>
      </If>
      <Scroll scrollbar={scrollbarTheme} smoothWheel testID="details-panel-scroll" bounces={edges.limit() > 0} class="min-h-0 shrink" contentClass="min-w-0" fadingEdgeLength={edges.fade()} onLayout={edges.view}>
        <View class="min-w-0" onLayout={edges.content}>
          <SummaryContent thread={props.thread} kind={props.kind} />
        </View>
      </Scroll>
    </View>
  );
}

function ToolRail(props: {
  state: ToolsState; maxHeight: number; close: () => void; place: (kind: Tool, y: number) => void;
}) {
  const thread = () => props.state.thread;
  const holding = signal<boolean | null>(null);
  const edges = scrollEdges();
  const showCrew = () => holding() ?? crewShown(props.state);
  const shown = (kind: ToolPanel) => kind === "crew" ? showCrew() : toolShown[kind](props.state);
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
      <View testID="details-card" class="w-7 overflow-hidden"
        onTouchStartCapture={() => holding.set(crewShown(props.state))} onTouchEnd={() => holding.set(null)} onTouchCancel={() => holding.set(null)}
        style={{ maxHeight: props.maxHeight }}>
        <If when={!isNarrow()}><View class="shrink-0" style={{ height: RAIL_HEADER }} /></If>
        <Scroll smoothWheel testID="details-scroll" bounces={edges.limit() > 0} scrollbar={false} class="min-h-0 shrink" fadingEdgeLength={edges.fade()} onLayout={edges.view}>
          <View class="items-center py-1" onLayout={edges.content}>
          {item("changes")}
          {item("links")}
          {item("crew")}
          {item("tasks")}
          {button("files")}
          {button("terminal")}
          {nativeBrowser && button("browser")}
          {button("side")}
          {item("location")}
          {item("context")}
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

export function ToolsVeil(props: { active: boolean; over: "chat" | "workbench" }) {
  const resultPane = ResultContext();
  const flush = () => props.over === "workbench";
  return <SideVeil testID={`tools-veil-${props.over}`} shown={props.active && panelCovers() && !resultPane?.reading()}
    right={flush() ? 0 : EDGE} width={TOOLS_WIDTH + EDGE + (flush() ? EDGE : 0)} top={flush() ? titleBarHeight() + 1 : undefined} />;
}

export function ThreadTools(props: { thread: ThreadView; width: number; room?: number; workbenchToggle: boolean }) {
  const resultPane = ResultContext();
  watch(() => localOnline() && props.thread.threadId, (ready) => { if (ready) void loadEditors(); });
  const crew = computed(() => crewStatus(props.thread));
  const links = computed(() => linkAttention(props.thread));
  const git = createGitControls(() => props.thread);
  const online = () => isOnline(props.thread.envId);
  const height = () => Math.max(96, windowSize().height - WINDOW_RESERVE);
  const expanded = () => panelExpanded(props.width);
  const panelHeight = () => panelCovers() && props.room ? Math.max(96, Math.min(height(), props.room - STAGE_TOP - shelfHeight)) : height();
  const offsets = signal<Partial<Record<Tool, number>>>({});
  const cardHeights = signal<Partial<Record<ToolPanel, number>>>({});
  const refs = new Map<Tool, ViewRef>();
  const swapped = signal(false);
  const clearance = TitleBarClearance();
  let anchor: ViewRef | undefined;
  let summon: ViewRef | undefined;
  let cardFocused = false;
  let toolsFocused = false;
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
    expandTools(panelDocks(props.width) && !temporaryTools(), carried ? [carried, ...attention()] : attention());
  });
  const summonRail = () => {
    summoned = !detailsOpen();
    toggleDetails();
  };
  const shown = () => detailsOpen() && !resultPane?.reading();
  watch(shown, () => { toolsFocused = false; });
  const card = () => expanded() ? null : toolPanel();
  const dismissible = () => temporaryTools() || temporaryExpanded() || card() !== null;
  const cancel = () => {
    if (cancelReviewConfirmation()) return;
    const kind = toolPanel();
    if (kind && !expanded()) {
      const back = cardFocused;
      toolPanel.set(null);
      if (back) refs.get(kind)?.focus();
    } else if (temporaryTools() || temporaryExpanded()) {
      const back = toolsFocused;
      dismissTools();
      if (back) summon?.focus();
    } else toolPanel.set(null);
  };
  const cards = () => {
    const kind = card();
    return kind ? [kind] : [];
  };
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
      onFocusWithin={(within) => { cardFocused = within; }}
      onSize={(size) => cardHeights.update((all) => all[kind] === size ? all : { ...all, [kind]: size })} />
  );
  return (
    <View ref={(view) => { anchor = view; }} class="shrink-0 flex-row items-center"
      style={{ marginRight: -clearance.right(), paddingRight: clearance.right() }}>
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
      <If when={shown()}>
        <Overlay anchor={anchor} placement="bottom" align="end" offset={14} margin={EDGE} style={{ pointerEvents: "box-none" }}
          onPosition={({ bounds }) => toolsBounds.set(bounds)}
          onPressOutside={dismissible() && !dialogShown() ? dismissTools : undefined}
          onCancel={dismissible() || toolPanel() ? cancel : undefined}>
          <ThreadGit.Provider value={git}>
            <Float enter={arrives()} pressThrough>
              <View testID="tools-stage" class="items-end"
                onFocusIn={() => { toolsFocused = true; }} onFocusOut={() => { toolsFocused = false; }}
                style={{ pointerEvents: "box-none", ...(expanded() ? { width: TOOLS_WIDTH, height: panelHeight() } : {}) }}>
                <If when={!isNarrow()}>
                  <View class="absolute right-0 top-1 z-10">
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
                <If when={expanded()}>
                  <View testID="tools-surface" class="w-full overflow-hidden" style={{ paddingTop: PANEL_TOP, maxHeight: panelHeight() }}>
                    <ToolsPanel state={state} maxHeight={panelHeight() - PANEL_TOP} />
                  </View>
                </If>
                <If when={!expanded()}>
                  <ToolRail state={state} maxHeight={height()} close={() => toolPanel.set(null)} place={place} />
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
