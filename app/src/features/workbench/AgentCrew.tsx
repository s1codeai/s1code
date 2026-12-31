import { Canvas, computed, Scroll, token, View } from "nsh";
import { t } from "nsh/i18n";
import { keptScroll } from "../../lib/scroll";
import { formatAge, formatDuration, joinParts, tn } from "../../i18n/format";
import { allThreads, approvals, isOnline, threadKey } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { AgentLogo, CloudMark } from "../../ui/AgentLogo";
import { AppMark } from "../../ui/AppMark";
import { corner } from "../../ui/control";
import { Icon } from "../../ui/Icon";
import { PanelNote } from "../../ui/PanelBar";
import { Pressable } from "../../ui/Pressable";
import { Tip } from "../../ui/Tip";
import { VirtualRows } from "../../ui/VirtualRows";
import { Txt } from "../../ui/Txt";
import { agentKind, threadModelLabel } from "../../shared/models";
import { agentName } from "../../shared/names";
import { openSideChat, openWorkbench, workbenchOwner } from "../../shared/panes";
import { approvalSubject } from "../composer/approvalText";
import { resultPreview } from "../thread/preview";
import { SubagentMenu } from "../thread/SubagentMenu";
import { SummaryBody, SummaryIcon, SummaryItem } from "./DetailsParts";
import { crewCounts, crewDuration, crewLooks, crewMembers, crewRows, crewSummary, featuredMember, showCrewGraph, type CrewMember } from "./crew";
import { scrollbarTheme } from "../../ui/scrollbar";

export const membersOf = (thread: ThreadView) => crewMembers(thread, allThreads(), approvals(), isOnline(thread.envId));
export const crewStatus = (thread: ThreadView) => crewSummary(membersOf(thread));

export function openCrew(thread: ThreadView) {
  if (workbenchOwner() !== threadKey(thread)) return;
  const rows = crewRows(thread, allThreads());
  const first = rows[0];
  if (!first) return;
  if (rows.length === 1) openSideChat(first.thread.threadId, thread.envId, thread.threadId);
  else openWorkbench("crew");
}

export function openMember(member: CrewMember) {
  openSideChat(member.thread.threadId, member.thread.envId);
}

export function titleOf(thread: ThreadView) {
  return thread.title || t("chip.subagent");
}

export function statusOf(member: CrewMember) {
  if (member.requests > 0) {
    if (member.approval || member.thread.pendingRequest === "approval") return t("crew.state.approval");
    return t("crew.state.question");
  }
  return crewLooks[member.state].label();
}

function detailOf(member: CrewMember) {
  const thread = member.thread;
  if (member.approval) return approvalSubject(member.approval);
  if (member.requests > 0) return thread.pendingQuestionPreview?.trim() || titleOf(thread);
  if (thread.busy || thread.status === "running") return member.progress || titleOf(thread);
  return resultPreview(thread.delegationResult?.preview ?? "").text || titleOf(thread);
}

function accessibleName(member: CrewMember) {
  const title = titleOf(member.thread);
  const detail = detailOf(member);
  const status = member.requests > 1 && member.approval ? tn("crew.approvals", member.requests) : statusOf(member);
  return joinParts([title, threadModelLabel(member.thread), status, detail === title ? "" : detail, t("crew.openHint")].filter(Boolean));
}

function Face(props: { member: CrewMember }) {
  const thread = () => props.member.thread;
  return (
    <View class="relative size-10 shrink-0 items-center justify-center rounded-full border border-line-2 bg-raised shadow-sm"
      classList={{ "border-warning": props.member.requests > 0 }}>
      <AgentLogo kind={agentKind(thread().agentId, thread().envId)} cloud={thread().cloud} size={18} />
      <View class="absolute -bottom-0.5 -right-0.5 size-2.5 rounded-full border-2 border-raised"
        classList={{ [crewLooks[props.member.state].dot]: true }} />
    </View>
  );
}

function CrewGraph(props: { members: CrewMember[] }) {
  return (
    <View class="relative w-full items-center pb-1" testID="crew-tree">
      <Canvas class="absolute inset-0" draw={(cx, size) => {
        cx.fillStyle = token("line-1");
        for (let x = size.width / 2 % 15; x < size.width; x += 15) {
          for (let y = 6; y < size.height - 40; y += 15) {
            cx.beginPath();
            cx.arc(x, y, 0.8, 0, 2 * Math.PI);
            cx.fill();
          }
        }
        const members = props.members;
        const start = size.width / 2;
        const root = 36;
        const end = 80;
        cx.lineWidth = 1.75;
        for (const [index, member] of members.entries()) {
          const target = (index + 0.5) * size.width / members.length;
          cx.strokeStyle = member.requests > 0 ? token("warning") : token("line-2");
          cx.beginPath();
          cx.moveTo(start, root);
          cx.bezierCurveTo(start, end - 10, target, root + 8, target, end);
          cx.stroke();
        }
      }} />
      <View testID="crew-lead" accessibilityLabel={t("crew.lead")}><AppMark /></View>
      <View class="mt-10 w-full flex-row">
        <Each of={props.members} key={(member) => threadKey(member.thread)}>
          {(member) => (
            <View class="min-w-0 flex-1">
              <SubagentMenu thread={member().thread} trigger={
                <Pressable shape="row" label={accessibleName(member())} testID={`crew-node-${member().thread.threadId}`}
                  onPress={() => openMember(member())}>
                  <View class="w-full items-center gap-0.5 px-1 py-1">
                    <Face member={member()} />
                    <View class="max-w-full pt-1">
                      <Txt weight="medium" size="small" lines={1}>{titleOf(member().thread)}</Txt>
                    </View>
                    <Txt tone={crewLooks[member().state].tone} size="kbd" lines={1}>{statusOf(member())}</Txt>
                  </View>
                </Pressable>
              } />
            </View>
          )}
        </Each>
      </View>
    </View>
  );
}

function Branch(props: { member: CrewMember }) {
  return (
    <>
      <Each of={props.member.rails}>
        {(on) => <View class="relative w-4 self-stretch">
          <If when={on()}><View class="absolute inset-y-0 left-1/2 w-px bg-dot" /></If>
        </View>}
      </Each>
      <View class="relative w-4 self-stretch">
        <View class="absolute left-1/2 top-0 w-px bg-dot" classList={{ "bottom-1/2": props.member.last, "bottom-0": !props.member.last }} />
        <View class="absolute left-1/2 right-0 top-1/2 h-px bg-dot" />
      </View>
    </>
  );
}

function ProgressRow(props: { member: CrewMember; nested?: boolean }) {
  const thread = () => props.member.thread;
  const waiting = () => props.member.requests > 0;
  const time = () => {
    const duration = crewDuration(thread());
    return duration === undefined ? formatAge(thread().updatedAt, Date.now(), "short") : t("crew.took", { duration: formatDuration(duration) });
  };
  const row = () => (
    <Pressable shape="row" label={accessibleName(props.member)}
      testID={`details-session-${thread().threadId}`} onPress={() => openMember(props.member)}>
      <View class="w-full min-w-0 flex-row items-center px-2">
        <If when={props.nested}><Branch member={props.member} /></If>
        <View class="relative w-4 shrink-0 self-stretch justify-center">
          <AgentLogo kind={agentKind(thread().agentId, thread().envId)} size={16} />
          <If when={props.nested && props.member.branches}>
            <View class="absolute bottom-0 left-1/2 top-1/2 mt-2 w-px bg-dot" />
          </If>
        </View>
        <View class="min-w-0 flex-1 gap-0.5 px-2 py-2.5">
          <View class="min-w-0 flex-row items-center gap-1">
            <If when={thread().cloud}><CloudMark /></If>
            <Txt weight="semibold" grow lines={1}>{agentName(thread().agentId, thread().envId)}</Txt>
            <Txt size="kbd" tone="4" lines={1} tabular>{time()}</Txt>
            <Txt size="kbd" tone={crewLooks[props.member.state].tone} lines={1}>{statusOf(props.member)}</Txt>
          </View>
          <If when={detailOf(props.member) !== titleOf(thread())}>
            <Txt size="small" tone="2" lines={1}>{titleOf(thread())}</Txt>
          </If>
          <Txt tone={waiting() ? "warning" : "2"} size="small" lines={3}>{detailOf(props.member)}</Txt>
        </View>
        <Icon name="chevron-right" size={16} tone={waiting() ? "warning" : "4"} />
      </View>
    </Pressable>
  );
  return <SubagentMenu thread={thread()} trigger={row()} />;
}

function Counts(props: { members: CrewMember[] }) {
  const counts = () => crewCounts(props.members.map((member) => member.state));
  return (
    <View class="flex-row flex-wrap items-center gap-2 px-2 py-1" testID="crew-headline">
      <Each of={counts()} key={(entry) => entry.state}>
        {(entry) => <Txt size="small" tone={crewLooks[entry().state].tone} tabular>{crewLooks[entry().state].count(entry().count)}</Txt>}
      </Each>
    </View>
  );
}

function FeaturedTask(props: { member: CrewMember; single: boolean }) {
  const thread = () => props.member.thread;
  const title = () => titleOf(thread());
  const detail = computed(() => detailOf(props.member));
  const waiting = () => props.member.requests > 0;
  const action = () => {
    if (!waiting()) return t("crew.open");
    return props.member.approval || thread().pendingRequest === "approval" ? t("tools.review") : t("tools.answer");
  };
  const row = () => (
    <Pressable shape="row" label={accessibleName(props.member)} onPress={() => openMember(props.member)}
      testID={waiting() ? "crew-answer" : `details-session-${thread().threadId}`}
      tooltip={<Tip placement="left" label={joinParts([action(), threadModelLabel(thread())])} detail={detail()} />}>
      <View class={`min-w-0 flex-row items-center gap-2 px-2 ${corner.row}`}
        classList={{ "py-1.5": props.single, "h-7": !props.single, "bg-warning/10": waiting() }}>
        <SummaryIcon><AgentLogo kind={agentKind(thread().agentId, thread().envId)} cloud={thread().cloud} size={16} /></SummaryIcon>
        <View class="min-w-0 flex-1 gap-0.5">
          <View class="min-w-0 flex-row items-center gap-1">
            <Txt weight="medium" grow lines={1}>{title()}</Txt>
            <Txt size="kbd" tone={crewLooks[props.member.state].tone} lines={1}>{statusOf(props.member)}</Txt>
          </View>
          <If when={props.single}>
            <Txt size="small" tone={waiting() ? "warning" : "3"} lines={1}>
              {detail() === title() ? threadModelLabel(thread()) : detail()}
            </Txt>
          </If>
        </View>
        <Icon name={waiting() ? "reply" : "chevron-right"} size={16} tone={waiting() ? "warning" : "4"} />
      </View>
    </Pressable>
  );
  return <SubagentMenu thread={thread()} trigger={row()} />;
}

export function CrewSummary(props: { thread: ThreadView }) {
  const members = computed(() => membersOf(props.thread));
  return (
    <SummaryBody testID="crew-summary">
      <If when={featuredMember(members())}>
        {(member) => <FeaturedTask member={member()} single={members().length === 1} />}
      </If>
      <If when={members().length > 1}>
        <SummaryItem label={t("crew.all")} testID="crew-open" onPress={() => openCrew(props.thread)}>
          <SummaryIcon><Icon name="arrow-right" size={16} tone="3" /></SummaryIcon>
          <Txt size="small" tone="3" grow lines={1}>{t("crew.all")}</Txt>
        </SummaryItem>
      </If>
    </SummaryBody>
  );
}

export function CrewPanel(props: { thread: ThreadView }) {
  const members = computed(() => membersOf(props.thread));
  const graph = () => showCrewGraph(members());
  const rows = () => graph() ? [...members()].sort((a, b) => b.thread.updatedAt - a.thread.updatedAt) : members();
  return (
    <Scroll scrollbar={scrollbarTheme} smoothWheel testID="crew-panel" class="min-h-0 flex-1" contentClass="p-3" {...keptScroll(() => `crew:${threadKey(props.thread)}`)}>
      <View class="px-2 pt-1.5">
        <Txt size="heading" weight="semibold">{t("tools.crew")}</Txt>
      </View>
      <If when={members().length > 0} else={<PanelNote text={t("crew.empty")} />}>
        <Counts members={members()} />
        <If when={graph()} else={
          <View class="h-10 flex-row items-center gap-2 px-2" testID="crew-lead">
            <AgentLogo kind={agentKind(props.thread.agentId, props.thread.envId)} size={16} />
            <Txt tone="2" grow lines={1}>{threadModelLabel(props.thread)}</Txt>
            <Txt size="small" tone="3">{t("crew.lead")}</Txt>
          </View>
        }>
          <View class="items-center pt-4">
            <CrewGraph members={members()} />
          </View>
          <View class="px-2 py-2"><Txt size="small" tone="3" weight="medium">{t("crew.recent")}</Txt></View>
        </If>
        <VirtualRows each={rows()} keyExtractor={(member) => threadKey(member.thread)} estimatedItemSize={80}>
          {(member) => <ProgressRow member={member()} nested={!graph()} />}
        </VirtualRows>
      </If>
    </Scroll>
  );
}
