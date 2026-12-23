import { nativeBrowser } from "../../store/browser";
import { control, corner } from "../../ui/control";
import { ContextMenu } from "../../ui/Menu";
import { computed, Scroll, View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { detailsRowVisible, sectionOpen, type ToolPanel } from "../../shared/layout";
import { workspaceName } from "../../shared/names";
import { openIssue, openPullRequest, openWorkbench } from "../../shared/panes";
import { isOnline, projectOf } from "../../store/session";
import type { PullRequestView, ThreadIssueView, ThreadView } from "../../store/types";
import { AgentLogo, CloudMark } from "../../ui/AgentLogo";
import { Icon } from "../../ui/Icon";
import { Chevron, Reveal } from "../../ui/motion";
import { FADE, scrollEdges } from "../../ui/scrollEdges";
import { focusRing, type Tone, rowHover } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { agentKind } from "../../shared/models";
import { prState, pullRequestIcon, pullRequestTone } from "../thread/PullRequests";
import { membersOf, openCrew, openMember, statusOf, titleOf } from "./AgentCrew";
import { openChanges } from "./ChangesSummary";
import { byUrgency, crewLooks, type CrewMember } from "./crew";
import { SummaryPlacement } from "./DetailsParts";
import { editorLabel, openInEditor, preferredEditorFor } from "./editors";
import { refreshGitState } from "./git";
import { issueLook } from "./LinkedSummary";
import { NextStep } from "./NextStep";
import { branchOf, opensInEditor } from "./OpenInSummary";
import { pullRequestFocus } from "./pullRequestStatus";
import {
  blockedReason, crewShown, Glyph, isDirect, pressRow, rowNote, RowsMenu, SummaryContent, toolLabel, toolShown,
  type Direct, type Tool, type ToolsState,
} from "./toolParts";
import { scrollbarTheme } from "../../ui/scrollbar";

export const TOOLS_WIDTH = 276;

export type Density = "full" | "compact" | "essential";

const ROW = 28;
const DIVIDER = 9;
const CHROME = 32;
const LIST_LIMIT = 4;
const DIRECT: Direct[] = nativeBrowser ? ["files", "terminal", "browser", "side"] : ["files", "terminal", "side"];
const INFO: ToolPanel[] = ["context", "location"];

const toolRow = `shrink-0 flex-row items-center gap-2 ${control[28].height} ${corner.row}`;

const shownCount = (count: number) => Math.min(count, LIST_LIMIT);
const capped = <T,>(items: T[]) => items.length > LIST_LIMIT ? items.slice(0, LIST_LIMIT - 1) : items;

function rowClass(open: boolean, blocked: boolean) {
  return { [rowHover]: !open, "opacity-40": blocked };
}

function Row(props: {
  testID: string; label: string; icon: JSX.Element; note?: JSX.Element; quiet?: boolean; hint?: string; onPress: () => void;
}) {
  return (
    <View role="button" testID={props.testID} accessibilityLabel={props.label} accessibilityHint={props.hint}
      class={`group ${toolRow} px-2 ${rowHover} ${focusRing}`}
      onPress={props.onPress}>
      <View class="w-4 shrink-0 items-center">{props.icon}</View>
      <Txt grow lines={1} tone={props.quiet ? "3" : undefined}>{props.label}</Txt>
      {props.note}
    </View>
  );
}

function Note(props: { text?: string; tone?: Tone }) {
  return <If when={props.text}>{(text) => <Txt size="small" tone={props.tone ?? "3"} lines={1} shrink tabular>{text()}</Txt>}</If>;
}

function AllRow(props: { testID: string; label: string; onPress: () => void }) {
  return <Row testID={props.testID} label={props.label} quiet icon={<Icon name="more" size={16} tone="3" />} onPress={props.onPress} />;
}

function PullRow(props: { thread: ThreadView; pr: PullRequestView }) {
  const open = () => props.pr.state === "open";
  const focus = () => pullRequestFocus(props.pr);
  const label = () => [t("pr.number", { number: props.pr.number }), props.pr.title].filter(Boolean).join(" ");
  return (
    <Row testID={`tools-pr-${props.pr.number}`} label={label()}
      icon={<Icon name={pullRequestIcon(props.pr)} size={16} tone={pullRequestTone(props.pr)} />}
      note={<Note text={open() && !props.pr.isDraft ? focus().label : prState(props.pr)} tone={open() ? focus().tone : "3"} />}
      onPress={() => openPullRequest(props.thread, props.pr)} />
  );
}

function IssueRow(props: { thread: ThreadView; issue: ThreadIssueView }) {
  const look = issueLook(props);
  return (
    <Row testID={`tools-issue-${props.issue.displayKey}`} label={`${props.issue.displayKey} ${look.title()}`}
      icon={<Icon name={look.icon()} size={16} tone={look.tone()} />}
      note={<Note text={look.note()} tone={look.failure() ? "warning" : "3"} />}
      onPress={() => openIssue(props.thread, props.issue)} />
  );
}

function LinkRows(props: { thread: ThreadView }) {
  const prs = () => detailsRowVisible("pr") ? props.thread.pullRequests : [];
  const issues = () => detailsRowVisible("issues") ? props.thread.issues : [];
  return (
    <>
      <If when={detailsRowVisible("pr") && props.thread.gitStatus?.prLookupFailed}>
        <Row testID="tools-pr-unknown" label={t("tools.unknownBranch")} quiet hint={t("files.retry")}
          icon={<Icon name="refresh" size={16} tone="warning" />}
          onPress={() => { if (isOnline(props.thread.envId)) refreshGitState(props.thread); }} />
      </If>
      <Each of={capped(prs())} key={(pr) => pr.url}>{(pr) => <PullRow thread={props.thread} pr={pr()} />}</Each>
      <If when={prs().length > LIST_LIMIT}>
        <AllRow testID="tools-pr-all" label={t("tools.allPullRequests", { count: prs().length })} onPress={() => openWorkbench("linked")} />
      </If>
      <Each of={capped(issues())} key={(issue) => issue.url}>{(issue) => <IssueRow thread={props.thread} issue={issue()} />}</Each>
      <If when={issues().length > LIST_LIMIT}>
        <AllRow testID="tools-issue-all" label={t("tools.allIssues", { count: issues().length })} onPress={() => openWorkbench("linked")} />
      </If>
    </>
  );
}

function CrewRow(props: { member: CrewMember }) {
  const thread = () => props.member.thread;
  return (
    <Row testID={`details-session-${thread().threadId}`} label={titleOf(thread())}
      icon={<AgentLogo kind={agentKind(thread().agentId, thread().envId)} size={16} />}
      note={
        <View class="shrink-0 flex-row items-center gap-1.5">
          <If when={thread().cloud}><CloudMark /></If>
          <Note text={statusOf(props.member)} tone={crewLooks[props.member.state].tone} />
        </View>
      }
      onPress={() => openMember(props.member)} />
  );
}

function CrewRows(props: { thread: ThreadView }) {
  const members = computed(() => byUrgency(membersOf(props.thread)));
  return (
    <>
      <Each of={capped(members())} key={(member) => member.thread.threadId}>{(member) => <CrewRow member={member()} />}</Each>
      <If when={members().length > LIST_LIMIT}>
        <AllRow testID="crew-open" label={t("crew.allCount", { count: members().length })} onPress={() => openCrew(props.thread)} />
      </If>
    </>
  );
}

function EditorRow(props: { state: ToolsState; open: boolean; editor: string; onEditor: () => void; onToggle: () => void }) {
  const thread = () => props.state.thread;
  return (
    <View class={`group shrink-0 flex-row items-center ${control[28].height} ${corner.row}`}>
      <View role="button" testID="tools-open-editor" accessibilityLabel={t("details.openIn", { editor: props.editor })}
        class={`min-w-0 flex-1 flex-row items-center gap-2 pl-2 pr-1.5 ${control[28].height} ${corner.rowStart} ${focusRing}`}
        classList={rowClass(props.open, false)} onPress={props.onEditor}>
        <Glyph kind="location" thread={thread()} tone="3" hover={false} />
        <Txt grow lines={1}>{toolLabel("location", thread())}</Txt>
        {() => rowNote("location", props.state)}
      </View>
      <View role="button" testID="tools-row-location"
        accessibilityLabel={t("tools.moreLocations")} accessibilityState={{ expanded: props.open }}
        class={`shrink-0 items-center justify-center ${control[28].square} ${corner.rowEnd} ${focusRing}`}
        classList={rowClass(props.open, false)} onPress={props.onToggle}>
        <Chevron open={props.open} size={16} tone="4" />
      </View>
    </View>
  );
}

function PanelRow(props: { kind: Tool; state: ToolsState; onPress: () => void }) {
  const thread = () => props.state.thread;
  const open = () => !isDirect(props.kind) && sectionOpen(props.kind);
  const blocked = () => blockedReason(props.kind, thread());
  const editor = () => props.kind === "location" && opensInEditor(thread()) ? preferredEditorFor(thread()) : undefined;
  return (
    <If when={editor()} else={
      <View role="button" testID={`tools-row-${props.kind}`}
        accessibilityLabel={toolLabel(props.kind, thread())} accessibilityHint={blocked() ?? undefined}
        accessibilityState={{ disabled: !!blocked(), expanded: isDirect(props.kind) ? undefined : open() }}
        class={`group ${toolRow} px-2 ${focusRing}`}
        classList={rowClass(open(), !!blocked())}
        onPress={props.onPress}>
        <View class="w-4 shrink-0 items-center"><Glyph kind={props.kind} thread={thread()} tone="3" hover={false} /></View>
        <Txt grow lines={1}>{toolLabel(props.kind, thread())}</Txt>
        {() => rowNote(props.kind, props.state)}
      </View>
    }>
      {(choice) => <EditorRow state={props.state} open={open()} editor={editorLabel(choice().kind)} onToggle={props.onPress}
        onEditor={() => openInEditor(thread(), choice().kind, undefined, true)} />}
    </If>
  );
}

function PanelItem(props: { kind: Tool; state: ToolsState; last?: boolean }) {
  const summary = () => isDirect(props.kind) ? undefined : props.kind;
  const open = () => !isDirect(props.kind) && sectionOpen(props.kind);
  let reach: ViewRef | undefined;
  const activate = () => {
    pressRow(props.kind, props.state.thread);
    if (open()) reach?.reveal({ vertical: "nearest", animated: false });
  };
  return (
    <View class={`shrink-0 ${corner.row}`} classList={{ "bg-surface-1": open(), "mb-0.5": open() && !props.last }}>
      <View ref={(view) => { reach = view; }} class="pointer-events-none absolute left-0 w-px" style={{ top: -FADE, bottom: props.last ? 0 : -FADE }} />
      <PanelRow kind={props.kind} state={props.state} onPress={activate} />
      <If when={summary()}>
        {(kind) => (
          <Reveal open={open()} content={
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

function DirectStrip(props: { state: ToolsState }) {
  const thread = () => props.state.thread;
  return (
    <View testID="tools-direct" class="h-7 shrink-0 flex-row items-center gap-0.5">
      <Each of={DIRECT}>
        {(kind) => {
          const blocked = () => blockedReason(kind(), thread());
          return (
            <View role="button" testID={`tools-row-${kind()}`}
              accessibilityLabel={toolLabel(kind(), thread())} accessibilityHint={blocked() ?? undefined}
              accessibilityState={{ disabled: !!blocked() }}
              class={`group min-w-0 flex-1 flex-row items-center justify-center gap-1.5 px-1.5 ${control[28].height} ${corner.row} ${focusRing}`}
              classList={rowClass(false, !!blocked())} onPress={() => pressRow(kind(), thread())}>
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

function ChangesRow(props: { state: ToolsState }) {
  const thread = () => props.state.thread;
  return (
    <Row testID="tools-row-changes" label={toolLabel("changes", thread())}
      icon={<Glyph kind="changes" thread={thread()} tone="3" hover={false} />}
      note={rowNote("changes", props.state)} onPress={() => openChanges(thread())} />
  );
}

export function ToolsPanel(props: { state: ToolsState; maxHeight: number }) {
  const thread = () => props.state.thread;
  const edges = scrollEdges();
  const shown = (kind: ToolPanel) => toolShown[kind](props.state);
  const listed = (row: "pr" | "issues", count: number) => detailsRowVisible(row) ? shownCount(count) : 0;
  const workRows = () => (shown("changes") ? 1 : 0) + (shown("links") ? listed("pr", thread().pullRequests.length) + listed("issues", thread().issues.length) : 0);
  const crewRows = () => crewShown(props.state) ? shownCount(props.state.crew().count) : 0;
  const infoRows = (density: Density) => INFO.filter((kind) => shown(kind) && (kind !== "location" || density !== "essential"));
  const heightOf = (density: Density) => {
    const work = workRows();
    const crew = crewRows() + (shown("tasks") ? 1 : 0);
    const direct = density === "full" ? DIRECT.length : 1;
    const info = infoRows(density).length;
    return CHROME + (1 + work + crew + direct + info) * ROW + ((work ? 1 : 0) + (crew ? 1 : 0) + (info ? 1 : 0)) * DIVIDER;
  };
  const density = (): Density => (["full", "compact"] as const).find((level) => heightOf(level) <= props.maxHeight) ?? "essential";
  const heading = () => {
    const branch = branchOf(thread());
    return branch ? t("tools.onBranch", { branch }) : workspaceName(projectOf(thread()));
  };
  const showsLocation = () => infoRows(density()).includes("location");
  return (
    <ContextMenu trigger={
      <View testID="tools-panel" class="w-full overflow-hidden" style={{ maxHeight: props.maxHeight }}>
        <View class="mb-1 h-7 shrink-0 flex-row items-center gap-2 pl-2 pr-9">
          <View class="w-4 shrink-0 items-center"><Icon name="branch" size={14} tone="3" /></View>
          <View class="min-w-0 flex-1"><Txt size="small" tone="3" lines={1} middle>{heading()}</Txt></View>
        </View>
        <Scroll scrollbar={scrollbarTheme} smoothWheel testID="tools-scroll" bounces={edges.limit() > 0} class="min-h-0 shrink" fadingEdgeLength={edges.fade()} onLayout={edges.view}>
          <View onLayout={edges.content} testID={`tools-density-${density()}`}>
            <NextStep thread={thread()} controls={props.state.git} />
            <If when={shown("changes")}><ChangesRow state={props.state} /></If>
            <If when={shown("links")}><LinkRows thread={thread()} /></If>
            <If when={workRows() > 0}><PanelDivider /></If>
            <If when={crewShown(props.state)}><CrewRows thread={thread()} /></If>
            <If when={shown("tasks")}><PanelItem kind="tasks" state={props.state} /></If>
            <If when={crewRows() > 0 || shown("tasks")}><PanelDivider /></If>
            <If when={density() === "full"} else={<DirectStrip state={props.state} />}>
              <Each of={DIRECT}>{(kind) => <PanelItem kind={kind()} state={props.state} />}</Each>
            </If>
            <If when={showsLocation()}><PanelItem kind="location" state={props.state} last={!shown("context")} /></If>
            <If when={shown("context")}>
              <PanelDivider />
              <PanelItem kind="context" state={props.state} last />
            </If>
          </View>
        </Scroll>
      </View>
    }>
      <RowsMenu />
    </ContextMenu>
  );
}
