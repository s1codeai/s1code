import { nativeBrowser } from "../../store/browser";
import { control, corner } from "../../ui/control";
import { ContextMenu, MenuSeparator, MenuItem } from "../../ui/Menu";
import { cleanup, computed, Scroll, View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { task } from "../../lib/reactive";
import { detailsRowVisible, sectionOpen, setSectionOpen, type ToolPanel } from "../../shared/layout";
import { openIssue, openPullRequest, openWorkbench } from "../../shared/panes";
import { isOnline } from "../../store/session";
import type { PullRequestView, ThreadIssueView, ThreadView } from "../../store/types";
import { ActionDrawer } from "../../ui/ActionDrawer";
import { AgentLogo, CloudMark } from "../../ui/AgentLogo";
import { Icon } from "../../ui/Icon";
import { Chevron, foldList, FoldRow, Reveal, Spinner } from "../../ui/motion";
import { AroundMenu } from "../../ui/RowHold";
import { FADE, scrollEdges } from "../../ui/scrollEdges";
import { focusRing, rowHeld, rowHover } from "../../ui/styles";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { agentKind } from "../../shared/models";
import { issueThing, LinkMenu, pullThing } from "../forge/LinkItems";
import { pullRequestIcon, pullRequestTone } from "../thread/PullRequests";
import { SubagentMenu } from "../thread/SubagentMenu";
import { membersOf, openCrew, openMember, statusOf, titleOf } from "./AgentCrew";
import { openChanges } from "./ChangesSummary";
import { byUrgency, crewLooks, type CrewMember } from "./crew";
import { SummaryPlacement } from "./DetailsParts";
import { refreshGitState } from "./git";
import { gitLook, GitMenuItems } from "./GitActions";
import { issueLook } from "./LinkedSummary";
import { MachineSection } from "./MachineLoad";
import { createNextStep, createPullLead, crewSlot, featuredPull, gitSlot, pullSlot, type NextStep } from "./nextStep";
import { OpenInBar } from "./OpenInBar";
import { MethodItems } from "./PullCard";
import { changesRowNote, pullRowNote, type RowNote } from "./rowNotes";
import {
  blockedReason, crewShown, Glyph, press, rowNote, RowsMenu, SummaryContent, toolLabel, toolShown,
  type Direct, type ToolsState,
} from "./toolParts";
import { scrollbarTheme } from "../../ui/scrollbar";

export const TOOLS_WIDTH = 220;

export type Density = "full" | "compact" | "essential";

const ROW = 28;
const DIVIDER = 9;
const CHROME = 32;
const LIST_LIMIT = 4;
const DIRECT: Direct[] = nativeBrowser ? ["files", "terminal", "browser", "side"] : ["files", "terminal", "side"];
const INFO: ToolPanel[] = ["context", "location"];

const toolRow = `shrink-0 flex-row items-center gap-2 ${control[28].height} ${corner.row}`;

const shownCount = (count: number) => Math.min(count, LIST_LIMIT);

function capped<T>(items: T[], keep?: (item: T) => boolean): T[] {
  if (items.length <= LIST_LIMIT) return items;
  const shown = items.slice(0, LIST_LIMIT - 1);
  const kept = keep && !shown.some(keep) ? items.find(keep) : undefined;
  return kept ? [...shown.slice(0, -1), kept] : shown;
}

function rowClass(blocked: boolean) {
  return { [rowHover]: !blocked, "opacity-40": blocked };
}

function Slot(props: { state: ToolsState; next: NextStep; at: string }) {
  const face = () => props.next.faceAt(props.at);
  const look = gitLook(props.state.git);
  const pull = () => props.next.lead()?.step;
  const plan = () => props.next.held();
  const methods = () => plan()?.source === "pull" && pull()?.kind() === "merge" ? pull() : undefined;
  const git = () => plan()?.source === "git" && look.hasMenu();
  const rest = () => plan()?.rest ?? [];
  return (
    <ActionDrawer face={face()} testID="tools-next" animate={props.next.animate} onMenuOpen={() => { if (git()) look.refresh(); }} menu={
      <If when={git() || methods() || rest().length > 0} else={<RowsMenu />}>
        <If when={git()}><GitMenuItems controls={props.state.git} scope="tools" /></If>
        <If when={methods()}>{(step) => <MethodItems step={step()} />}</If>
        <If when={(git() || methods()) && rest().length > 0}><MenuSeparator /></If>
        <Each of={rest()} key={(item) => item.id}>
          {(item) => <MenuItem testID={`tools-next-${item().id}`} icon={item().icon} label={item().label} disabled={item().disabled} onSelect={() => item().run()} />}
        </Each>
      </If>
    } />
  );
}

function PullLeadSource(props: { thread: ThreadView; pr: PullRequestView; next: NextStep }) {
  const lead = createPullLead(props);
  props.next.lead.set(lead);
  cleanup(() => props.next.lead.update((current) => current === lead ? null : current));
  return <></>;
}

function Row(props: {
  testID: string; label: string; number?: string; icon: JSX.Element; note?: JSX.Element; quiet?: boolean; hint?: string; tip?: string; onPress: () => void;
}) {
  const around = AroundMenu();
  return (
    <View role="button" testID={props.testID} accessibilityLabel={[props.number, props.label].filter(Boolean).join(" ")} accessibilityHint={props.hint}
      tooltip={props.tip ? <Tip label={props.tip} placement="left" /> : undefined}
      class={`group ${toolRow} px-2 ${rowHover} ${focusRing}`} classList={{ [rowHeld]: around?.() === true }}
      onPress={props.onPress}>
      <View class="w-4 shrink-0 items-center">{props.icon}</View>
      <If when={props.number}>{(number) => <View class="-mr-1 shrink-0"><Txt tabular>{number()}</Txt></View>}</If>
      <Txt grow lines={1} tone={props.quiet ? "3" : undefined}>{props.label}</Txt>
      {props.note}
    </View>
  );
}

function Note(props: { note?: RowNote }) {
  return (
    <If when={props.note}>
      {(note) => <View class="shrink-0"><Txt size="small" tone={note().tone} lines={1} tabular>{note().text}</Txt></View>}
    </If>
  );
}

function AllRow(props: { testID: string; label: string; onPress: () => void }) {
  return <Row testID={props.testID} label={props.label} quiet icon={<Icon name="more" size={16} tone="3" />} onPress={props.onPress} />;
}

function PullRow(props: { thread: ThreadView; pr: PullRequestView; next: NextStep }) {
  const lead = () => props.next.lead()?.url === props.pr.url ? props.next.lead() ?? undefined : undefined;
  const shown = () => lead()?.step.current() ?? props.pr;
  const note = () => pullRowNote(props.pr, lead());
  const open = () => openPullRequest(props.thread, props.pr);
  const row = () => (
    <Row testID={`tools-pr-${props.pr.number}`} number={t("pr.number", { number: props.pr.number })} label={props.pr.title ?? ""} tip={note().detail}
      icon={<Icon name={pullRequestIcon(shown())} size={16} tone={pullRequestTone(shown())} />}
      note={<Note note={note()} />} onPress={open} />
  );
  return <LinkMenu thing={pullThing(props.pr)} thread={props.thread} open={open} trigger={row()} />;
}

function IssueRow(props: { thread: ThreadView; issue: ThreadIssueView }) {
  const look = issueLook(props);
  const open = () => openIssue(props.thread, props.issue);
  const row = () => (
    <Row testID={`tools-issue-${props.issue.displayKey}`} number={props.issue.displayKey} label={look.title() ?? ""}
      icon={<Icon name={look.icon()} size={16} tone={look.tone()} />}
      note={<Note note={{ text: look.note() ?? "", tone: look.failure() ? "warning" : "3" }} />}
      onPress={open} />
  );
  return <LinkMenu thing={issueThing(props.issue)} thread={props.thread} open={open} trigger={row()} />;
}

function LinkRows(props: { state: ToolsState; next: NextStep }) {
  const thread = () => props.state.thread;
  const prs = () => detailsRowVisible("pr") ? thread().pullRequests : [];
  const issues = () => detailsRowVisible("issues") ? thread().issues : [];
  const rows = foldList(() => capped(prs(), (pr) => pr.url === props.next.lead()?.url).map((pr) => ({ id: pr.url, pr })), props.next.animate);
  const again = task(() => refreshGitState(thread()));
  return (
    <>
      <If when={detailsRowVisible("pr") && thread().gitStatus?.prLookupFailed}>
        <Row testID="tools-pr-unknown" label={t("tools.unknownPr")} quiet tip={t("tools.unknownBranch")} hint={t("files.retry")}
          icon={<If when={again.busy()} else={<Icon name="refresh" size={16} tone="warning" />}><Spinner size={16} tone="warning" /></If>}
          onPress={() => { if (isOnline(thread().envId)) void again(); }} />
      </If>
      <Each of={rows()} key={(row) => row.value.id}>
        {(row) => (
          <FoldRow open={!row().leaving} arriving={row().arriving}>
            <PullRow thread={thread()} pr={row().value.pr} next={props.next} />
            <Slot state={props.state} next={props.next} at={pullSlot(row().value.pr)} />
          </FoldRow>
        )}
      </Each>
      <If when={prs().length > LIST_LIMIT}>
        <AllRow testID="tools-pr-all" label={t("tools.allPullRequests", { count: prs().length })} onPress={() => openWorkbench("linked")} />
      </If>
      <Each of={capped(issues())} key={(issue) => issue.url}>{(issue) => <IssueRow thread={thread()} issue={issue()} />}</Each>
      <If when={issues().length > LIST_LIMIT}>
        <AllRow testID="tools-issue-all" label={t("tools.allIssues", { count: issues().length })} onPress={() => openWorkbench("linked")} />
      </If>
    </>
  );
}

function CrewRow(props: { member: CrewMember }) {
  const thread = () => props.member.thread;
  const row = () => (
    <Row testID={`details-session-${thread().threadId}`} label={titleOf(thread())}
      icon={<AgentLogo kind={agentKind(thread().agentId, thread().envId)} size={16} />}
      note={
        <View class="shrink-0 flex-row items-center gap-1.5">
          <If when={thread().cloud}><CloudMark /></If>
          <Note note={{ text: statusOf(props.member), tone: crewLooks[props.member.state].tone }} />
        </View>
      }
      onPress={() => openMember(props.member)} />
  );
  return <SubagentMenu thread={thread()} trigger={row()} />;
}

function CrewRows(props: { state: ToolsState; next: NextStep }) {
  const thread = () => props.state.thread;
  const members = computed(() => byUrgency(membersOf(thread())));
  const rows = foldList(() => capped(members()).map((member) => ({ id: member.thread.threadId, member })), props.next.animate);
  return (
    <>
      <Each of={rows()} key={(row) => row.value.id}>
        {(row) => (
          <FoldRow open={!row().leaving} arriving={row().arriving}>
            <CrewRow member={row().value.member} />
            <Slot state={props.state} next={props.next} at={crewSlot(row().value.member.thread)} />
          </FoldRow>
        )}
      </Each>
      <If when={members().length > LIST_LIMIT}>
        <AllRow testID="crew-open" label={t("crew.allCount", { count: members().length })} onPress={() => openCrew(thread())} />
      </If>
    </>
  );
}

function LauncherRow(props: { kind: Direct; state: ToolsState }) {
  const thread = () => props.state.thread;
  const blocked = () => blockedReason(props.kind, thread());
  return (
    <View role="button" testID={`tools-row-${props.kind}`} accessibilityLabel={toolLabel(props.kind, thread())} accessibilityHint={blocked() ?? undefined}
      accessibilityState={{ disabled: !!blocked() }} class={`group ${toolRow} px-2 ${focusRing}`} classList={rowClass(!!blocked())}
      onPress={() => press(props.kind, thread())}>
      <View class="w-4 shrink-0 items-center"><Glyph kind={props.kind} thread={thread()} tone="3" /></View>
      <Txt grow lines={1} tone="2" hoverTone="1">{toolLabel(props.kind, thread())}</Txt>
      {rowNote(props.kind, props.state)}
    </View>
  );
}

function SectionRow(props: { kind: ToolPanel; state: ToolsState; last?: boolean }) {
  const thread = () => props.state.thread;
  const open = () => sectionOpen(props.kind);
  let reach: ViewRef | undefined;
  const toggle = () => {
    setSectionOpen(props.kind, !open());
    if (open()) reach?.reveal({ vertical: "nearest", animated: false });
  };
  return (
    <View class="shrink-0">
      <View ref={(view) => { reach = view; }} class="pointer-events-none absolute left-0 w-px" style={{ top: -FADE, bottom: props.last ? 0 : -FADE }} />
      <View role="button" testID={`tools-row-${props.kind}`} accessibilityLabel={toolLabel(props.kind, thread())} accessibilityState={{ expanded: open() }}
        class={`group ${toolRow} px-2 ${rowHover} ${focusRing}`} onPress={toggle}>
        <View class="w-4 shrink-0 items-center"><Glyph kind={props.kind} thread={thread()} tone="3" /></View>
        <Txt grow lines={1} tone="2" hoverTone="1">{toolLabel(props.kind, thread())}</Txt>
        {() => rowNote(props.kind, props.state)}
        <View class="-mr-0.5 shrink-0"><Chevron open={open()} size={16} tone="4" /></View>
      </View>
      <Reveal open={open()} content={
        <View testID={`tools-open-${props.kind}`}>
          <SummaryPlacement.Provider value="inline">
            <SummaryContent thread={thread()} kind={props.kind} />
          </SummaryPlacement.Provider>
        </View>
      } />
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
              accessibilityState={{ disabled: !!blocked() }} tooltip={<Tip label={toolLabel(kind(), thread())} />}
              class={`group min-w-0 flex-1 items-center justify-center ${control[28].height} ${corner.row} ${focusRing}`}
              classList={rowClass(!!blocked())} onPress={() => press(kind(), thread())}>
              <Glyph kind={kind()} thread={thread()} tone="3" />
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
  const note = () => changesRowNote(props.state);
  return (
    <Row testID="tools-row-changes" label={toolLabel("changes", thread())} tip={note()?.detail}
      icon={<Glyph kind="changes" thread={thread()} tone="3" />}
      note={<If when={note()} else={rowNote("changes", props.state)}>{(value) => <Note note={value()} />}</If>} onPress={() => openChanges(thread())} />
  );
}

export function ToolsPanel(props: { state: ToolsState; maxHeight: number }) {
  const thread = () => props.state.thread;
  const edges = scrollEdges();
  const next = createNextStep(thread, props.state.git);
  const featured = () => {
    const pr = featuredPull(thread());
    return pr ? [pr] : [];
  };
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
  const showsLocation = () => infoRows(density()).includes("location");
  return (
    <ContextMenu area trigger={
      <View testID="tools-panel" class="w-full overflow-hidden" style={{ maxHeight: props.maxHeight }}>
        <Each of={featured()} key={(pr) => pr.url}>{(pr) => <PullLeadSource thread={thread()} pr={pr()} next={next} />}</Each>
        <View class="mb-1 h-7 shrink-0 pr-8"><OpenInBar thread={thread()} /></View>
        <Scroll scrollbar={scrollbarTheme} smoothWheel testID="tools-scroll" bounces={edges.limit() > 0} class="min-h-0 shrink" fadingEdgeLength={edges.fade()} onLayout={edges.view}>
          <View onLayout={edges.content} testID={`tools-density-${density()}`} classList={{ "pointer-events-none": next.shifting() }}>
            <If when={shown("changes")}><ChangesRow state={props.state} /></If>
            <Slot state={props.state} next={next} at={gitSlot} />
            <If when={shown("links")}><LinkRows state={props.state} next={next} /></If>
            <If when={workRows() > 0}><PanelDivider /></If>
            <FoldRow open={crewRows() > 0 || shown("tasks")} animate={next.animate}>
              <If when={crewShown(props.state)}><CrewRows state={props.state} next={next} /></If>
              <If when={shown("tasks")}><SectionRow kind="tasks" state={props.state} /></If>
              <PanelDivider />
            </FoldRow>
            <If when={density() === "full"} else={<DirectStrip state={props.state} />}>
              <Each of={DIRECT}>{(kind) => <LauncherRow kind={kind()} state={props.state} />}</Each>
            </If>
            <If when={showsLocation() || shown("context")}><PanelDivider /></If>
            <If when={showsLocation()}><MachineSection thread={thread()} /></If>
            <If when={shown("context")}><SectionRow kind="context" state={props.state} last /></If>
          </View>
        </Scroll>
      </View>
    }>
      <RowsMenu />
    </ContextMenu>
  );
}
