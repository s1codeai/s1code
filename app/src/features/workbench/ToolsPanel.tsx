import { ContextMenu } from "../../ui/Menu";
import { Scroll, untracked, View, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { detailsRowVisible, toolPanel, type ToolPanel } from "../../shared/layout";
import { workspaceName } from "../../shared/names";
import { projectOf } from "../../store/session";
import { Icon } from "../../ui/Icon";
import { Chevron, moving, Reveal } from "../../ui/motion";
import { FADE, scrollEdges } from "../../ui/scrollEdges";
import { raised, focusRing } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { SummaryPlacement } from "./DetailsParts";
import { editorLabel, openInEditor, preferredEditorFor } from "./editors";
import { GitActionButton, GitInSummary, hasGitAction } from "./GitActions";
import { branchOf, opensInEditor } from "./OpenInSummary";
import {
  blockedReason, Glyph, isDirect, press, RailButton, rowNote, RowsMenu, SummaryContent, toolLabel, toolShown,
  type Direct, type Tool, type ToolsState,
} from "./toolParts";

export const PANEL_WIDTH = 300;

export type Density = "full" | "compact" | "essential";

const ROW = 30;
const DIVIDER = 9;
const CHROME = 41;
const DIRECT: Direct[] = ["files", "terminal", "side"];
const TOP: ToolPanel[] = ["changes", "links", "crew", "tasks"];
const INFO: ToolPanel[] = ["context", "location"];

function rowClass(open: boolean, blocked: boolean) {
  return { "hover:bg-surface-2": !open, "opacity-40": blocked, "cursor-pointer": !blocked };
}

function EditorRow(props: { state: ToolsState; open: boolean; editor: string; onEditor: () => void }) {
  const thread = () => props.state.thread;
  return (
    <View class="group h-[30px] shrink-0 flex-row items-center rounded-(--radius-row)">
      <View role="button" testID="tools-open-editor" accessibilityLabel={t("details.openIn", { editor: props.editor })}
        class={`h-[30px] min-w-0 flex-1 flex-row items-center gap-[9px] rounded-l-(--radius-row) pl-2 pr-1.5 transition-colors duration-100 ${focusRing}`}
        classList={rowClass(props.open, false)} onPress={props.onEditor}>
        <Glyph kind="location" thread={thread()} tone="3" hover={false} />
        <Txt grow lines={1}>{toolLabel("location", thread())}</Txt>
        {() => rowNote("location", props.state)}
      </View>
      <View role="button" ref={(view) => props.state.register("location", view)} testID="tools-row-location"
        accessibilityLabel={t("tools.moreLocations")} accessibilityState={{ expanded: props.open }}
        class={`h-[30px] w-[30px] shrink-0 items-center justify-center rounded-r-(--radius-row) transition-colors duration-100 ${focusRing}`}
        classList={rowClass(props.open, false)} onPress={() => press("location", thread())}>
        <Chevron open={props.open} size={14} tone="4" />
      </View>
    </View>
  );
}

function PanelRow(props: { kind: Tool; state: ToolsState }) {
  const thread = () => props.state.thread;
  const open = () => !isDirect(props.kind) && toolPanel() === props.kind;
  const blocked = () => blockedReason(props.kind, thread());
  const editor = () => props.kind === "location" && opensInEditor(thread()) ? preferredEditorFor(thread()) : undefined;
  return (
    <If when={editor()} else={
      <View role="button" ref={(view) => props.state.register(props.kind, view)} testID={`tools-row-${props.kind}`}
        accessibilityLabel={toolLabel(props.kind, thread())} accessibilityHint={blocked() ?? undefined}
        accessibilityState={{ disabled: !!blocked(), expanded: isDirect(props.kind) ? undefined : open() }}
        class={`group h-[30px] shrink-0 flex-row items-center gap-[9px] rounded-(--radius-row) px-2 transition-colors duration-100 ${focusRing}`}
        classList={rowClass(open(), !!blocked())}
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
    }>
      {(choice) => <EditorRow state={props.state} open={open()} editor={editorLabel(choice().kind)}
        onEditor={() => openInEditor(thread(), choice().kind, undefined, true)} />}
    </If>
  );
}

function PanelItem(props: { kind: Tool; state: ToolsState; gitInside?: () => boolean }) {
  const summary = () => isDirect(props.kind) ? undefined : props.kind;
  const open = () => summary() !== undefined && toolPanel() === props.kind;
  let reach: ViewRef | undefined;
  const reveal = pending();
  let mounted = false;
  watch(open, (shown) => {
    if (shown && mounted) reveal.frame(() => reach?.reveal({ vertical: "nearest", animated: untracked(moving) }));
    mounted = true;
  });
  return (
    <View class="shrink-0 rounded-(--radius-box) transition-colors duration-150" classList={{ "bg-surface-1": open() }}>
      <View ref={(view) => { reach = view; }} class="pointer-events-none absolute left-0 w-px" style={{ top: -FADE, bottom: -FADE }} />
      <PanelRow kind={props.kind} state={props.state} />
      <If when={summary()}>
        {(kind) => (
          <Reveal open={open()} animate content={
            <View testID={`tools-open-${kind()}`}>
              <SummaryPlacement.Provider value="inline">
                <GitInSummary.Provider value={props.gitInside ?? (() => false)}>
                  <SummaryContent thread={props.state.thread} kind={kind()} />
                </GitInSummary.Provider>
              </SummaryPlacement.Provider>
            </View>
          } />
        )}
      </If>
    </View>
  );
}

function DirectStrip(props: { state: ToolsState }) {
  const thread = () => props.state.thread;
  return (
    <View testID="tools-direct" class="h-[30px] shrink-0 flex-row items-center gap-0.5">
      <Each of={DIRECT}>
        {(kind) => {
          const blocked = () => blockedReason(kind(), thread());
          return (
            <View role="button" ref={(view) => props.state.register(kind(), view)} testID={`tools-row-${kind()}`}
              accessibilityLabel={toolLabel(kind(), thread())} accessibilityHint={blocked() ?? undefined}
              accessibilityState={{ disabled: !!blocked() }}
              class={`group h-[30px] min-w-0 flex-1 flex-row items-center justify-center gap-1.5 rounded-(--radius-row) px-1.5 transition-colors duration-100 ${focusRing}`}
              classList={rowClass(false, !!blocked())} onPress={() => press(kind(), thread())}>
              <Glyph kind={kind()} thread={thread()} tone="3" hover={false} />
              <Txt size="small" tone="2" lines={1} shrink>{toolLabel(kind(), thread())}</Txt>
            </View>
          );
        }}
      </Each>
    </View>
  );
}

function PanelDivider() {
  return <View class="mx-2 my-1 h-px shrink-0 bg-line-1" />;
}

export function ToolsPanel(props: { state: ToolsState; maxHeight: number; collapse: () => void }) {
  const thread = () => props.state.thread;
  const git = props.state.git;
  const edges = scrollEdges();
  const shown = (kind: ToolPanel) => toolShown[kind](props.state);
  const gitRow = (density: Density) =>
    detailsRowVisible("git") && hasGitAction(git) && (density === "full" || git.git.busy() || Boolean(git.git.success()));
  const infoRows = (density: Density) => INFO.filter((kind) => shown(kind) && (kind !== "location" || density !== "essential"));
  const heightOf = (density: Density) => {
    const top = TOP.filter(shown).length + (gitRow(density) ? 1 : 0);
    const info = infoRows(density).length;
    const direct = density === "full" ? DIRECT.length : 1;
    return CHROME + (top + direct + info) * ROW + ((top ? 1 : 0) + (info ? 1 : 0)) * DIVIDER;
  };
  const density = (): Density => (["full", "compact"] as const).find((level) => heightOf(level) <= props.maxHeight) ?? "essential";
  const heading = () => {
    const branch = branchOf(thread());
    return branch ? t("tools.onBranch", { branch }) : workspaceName(projectOf(thread()));
  };
  const gitInside = () => !gitRow(density());
  const item = (kind: ToolPanel) => <If when={shown(kind)}><PanelItem kind={kind} state={props.state} gitInside={gitInside} /></If>;
  return (
    <ContextMenu trigger={
      <View testID="tools-panel" class={`overflow-hidden rounded-(--radius-card) shadow-md ${raised}`}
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
          <View onLayout={edges.content} testID={`tools-density-${density()}`}>
            {item("changes")}
            <If when={gitRow(density())}>
              <View testID="tools-row-git" class="shrink-0"><GitActionButton controls={git} scope="tools" layout="row" /></View>
            </If>
            {item("links")}
            {item("crew")}
            {item("tasks")}
            <If when={TOP.some(shown) || gitRow(density())}><PanelDivider /></If>
            <If when={density() === "full"} else={<DirectStrip state={props.state} />}>
              <Each of={DIRECT}>{(kind) => <PanelItem kind={kind()} state={props.state} />}</Each>
            </If>
            <If when={infoRows(density()).length > 0}><PanelDivider /></If>
            {item("context")}
            <If when={infoRows(density()).includes("location")}><PanelItem kind="location" state={props.state} /></If>
          </View>
        </Scroll>
      </View>
    }>
      <RowsMenu />
    </ContextMenu>
  );
}
