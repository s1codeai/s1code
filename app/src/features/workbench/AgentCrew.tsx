import { Canvas, computed, Scroll, token, View } from "nsh";
import { t } from "nsh/i18n";
import { formatAge, formatDuration, joinParts, tn } from "../../i18n/format";
import { allThreads, approvals, isOnline, threadKey } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { AgentLogo } from "../../ui/AgentLogo";
import { AppMark } from "../../ui/AppMark";
import { Icon } from "../../ui/Icon";
import { PanelNote } from "../../ui/PanelBar";
import { Pressable } from "../../ui/Pressable";
import { Button } from "../../ui/Button";
import { VirtualRows } from "../../ui/VirtualRows";
import { Txt } from "../../ui/Txt";
import { agentKind, threadModelLabel } from "../../shared/models";
import { agentName } from "../../shared/names";
import { openSideChat, openWorkbench, workbenchOwner } from "../../shared/panes";
import { approvalSubject } from "../composer/approvalText";
import { resultPreview } from "../thread/preview";
import { attentionNote, SummaryBody, SummaryFooter } from "./DetailsParts";
import { crewCounts, crewDuration, crewLooks, crewMembers, crewRows, crewSummary, featuredMember, showCrewGraph, type CrewMember } from "./crew";

const membersOf = (thread: ThreadView) => crewMembers(thread, allThreads(), approvals(), isOnline(thread.envId));
export const crewStatus = (thread: ThreadView) => crewSummary(membersOf(thread));

export function openCrew(thread: ThreadView) {
  if (workbenchOwner() !== threadKey(thread)) return;
  const rows = crewRows(thread, allThreads());
  const first = rows[0];
  if (!first) return;
  if (rows.length === 1) openSideChat(first.thread.threadId, thread.envId, thread.threadId);
  else openWorkbench("crew");
}

function openMember(member: CrewMember) {
  openSideChat(member.thread.threadId, member.thread.envId);
}

function titleOf(thread: ThreadView) {
  return thread.title || t("chip.subagent");
}

function statusOf(member: CrewMember) {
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

function Face(props: { member: CrewMember; compact: boolean }) {
  const thread = () => props.member.thread;
  return (
    <View class="relative shrink-0 items-center justify-center rounded-full border border-line-2 bg-raised shadow-sm"
      classList={{ "size-7": props.compact, "size-10": !props.compact, "border-warning": props.member.requests > 0 }}>
      <AgentLogo kind={agentKind(thread().agentId, thread().envId)} size={props.compact ? 16 : 18} />
      <View class="absolute -bottom-0.5 -right-0.5 size-2.5 rounded-full border-2 border-raised"
        classList={{ [crewLooks[props.member.state].dot]: true }} />
    </View>
  );
}

function CrewGraph(props: { members: CrewMember[]; compact?: boolean }) {
  const compact = () => props.compact === true;
  return (
    <View class="relative w-full items-center pb-1" testID="crew-tree">
      <Canvas class="absolute inset-0" draw={(cx, size) => {
        if (!compact()) {
          cx.fillStyle = token("line-1");
          for (let x = size.width / 2 % 15; x < size.width; x += 15) {
            for (let y = 6; y < size.height - 40; y += 15) {
              cx.beginPath();
              cx.arc(x, y, 0.8, 0, 2 * Math.PI);
              cx.fill();
            }
          }
        }
        const members = props.members;
        const start = size.width / 2;
        const root = compact() ? 28 : 36;
        const end = compact() ? 60 : 80;
        cx.lineWidth = compact() ? 1.35 : 1.75;
        for (const [index, member] of members.entries()) {
          const target = (index + 0.5) * size.width / members.length;
          cx.strokeStyle = member.requests > 0 ? token("warning") : token("line-2");
          cx.beginPath();
          cx.moveTo(start, root);
          cx.bezierCurveTo(start, end - 10, target, root + 8, target, end);
          cx.stroke();
        }
      }} />
      <View testID="crew-lead" accessibilityLabel={t("crew.lead")}><AppMark small={compact()} /></View>
      <View class="w-full flex-row" classList={{ "mt-7": compact(), "mt-10": !compact() }}>
        <Each of={props.members} key={(member) => threadKey(member.thread)}>
          {(member) => (
            <View class="min-w-0 flex-1">
              <Pressable shape="row" label={accessibleName(member())} testID={`crew-node-${member().thread.threadId}`}
                onPress={() => openMember(member())}>
                <View class="w-full items-center gap-0.5 px-1 py-1">
                  <Face member={member()} compact={compact()} />
                  <View class="max-w-full pt-1">
                    <Txt weight="medium" size="small" lines={1}>{titleOf(member().thread)}</Txt>
                  </View>
                  <Txt tone={crewLooks[member().state].tone} size="kbd" lines={1}>{statusOf(member())}</Txt>
                </View>
              </Pressable>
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

function ProgressRow(props: { member: CrewMember; compact?: boolean; nested?: boolean }) {
  const thread = () => props.member.thread;
  const waiting = () => props.member.requests > 0;
  const time = () => {
    const duration = crewDuration(thread());
    return duration === undefined ? formatAge(thread().updatedAt, Date.now(), "short") : t("crew.took", { duration: formatDuration(duration) });
  };
  return (
    <Pressable shape="row" label={accessibleName(props.member)}
      testID={`details-session-${thread().threadId}`} onPress={() => openMember(props.member)}>
      <View class="w-full min-w-0 flex-row items-center rounded-(--radius-row) px-2"
        classList={{ "bg-warning/10": waiting() && props.compact === true }}>
        <If when={props.nested}><Branch member={props.member} /></If>
        <View class="relative w-4 shrink-0 self-stretch justify-center">
          <AgentLogo kind={agentKind(thread().agentId, thread().envId)} size={16} />
          <If when={props.nested && props.member.branches}>
            <View class="absolute bottom-0 left-1/2 top-1/2 mt-2 w-px bg-dot" />
          </If>
        </View>
        <View class="min-w-0 flex-1 gap-0.5 px-2 py-2.5">
          <View class="min-w-0 flex-row items-center gap-1">
            <Txt weight="semibold" grow lines={1}>{agentName(thread().agentId, thread().envId)}</Txt>
            <If when={!props.compact}>
              <Txt size="kbd" tone="4" lines={1} tabular>{time()}</Txt>
            </If>
            <Txt size="kbd" tone={crewLooks[props.member.state].tone} lines={1}>{statusOf(props.member)}</Txt>
          </View>
          <If when={detailOf(props.member) !== titleOf(thread())}>
            <Txt size="small" tone="2" lines={1}>{titleOf(thread())}</Txt>
          </If>
          <Txt tone={waiting() ? "warning" : "2"} size="small" lines={props.compact ? 2 : 3}>{detailOf(props.member)}</Txt>
        </View>
        <Icon name="chevron-right" size={14} tone={waiting() ? "warning" : "4"} />
      </View>
    </Pressable>
  );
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

export function CrewSummary(props: { thread: ThreadView }) {
  const members = computed(() => membersOf(props.thread));
  const graph = () => showCrewGraph(members());
  const label = () => members().length === 1 ? t("crew.open") : t("crew.all");
  const note = () => {
    const status = crewSummary(members());
    const fallback = status.count === 1 ? t("tools.task") : t("tools.tasks", { count: status.count });
    return attentionNote(status, fallback) ?? { text: fallback, tone: "3" as const };
  };
  const waiting = () => {
    const member = featuredMember(members());
    return member && member.requests > 0 ? member : undefined;
  };
  return (
    <>
      <SummaryBody testID="crew-summary">
        <View class="px-1">
          <If when={graph()}><CrewGraph compact members={members()} /></If>
          <If when={!graph() && members().length > 1}><Counts members={members()} /></If>
          <If when={featuredMember(members())}>
            {(member) => <ProgressRow compact member={member()} />}
          </If>
        </View>
      </SummaryBody>
      <SummaryFooter>
        <Txt size="small" tone={note().tone} grow lines={1}>{note().text}</Txt>
        <If when={waiting()} else={
          <Button size="small" variant="outline" label={label()} testID="crew-open" onPress={() => openCrew(props.thread)} />
        }>
          {(member) => <Button size="small" variant="solid" testID="crew-answer"
            label={member().approval || member().thread.pendingRequest === "approval" ? t("tools.review") : t("tools.answer")}
            onPress={() => openMember(member())} />}
        </If>
      </SummaryFooter>
    </>
  );
}

export function CrewPanel(props: { thread: ThreadView }) {
  const members = computed(() => membersOf(props.thread));
  const graph = () => showCrewGraph(members());
  const rows = () => graph() ? [...members()].sort((a, b) => b.thread.updatedAt - a.thread.updatedAt) : members();
  return (
    <Scroll testID="crew-panel" class="min-h-0 flex-1" contentClass="p-3">
      <View class="px-2 pt-1.5">
        <Txt size="heading" weight="semibold">{t("tools.crew")}</Txt>
      </View>
      <If when={!isOnline(props.thread.envId)}><PanelNote text={t("tools.cached")} /></If>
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
