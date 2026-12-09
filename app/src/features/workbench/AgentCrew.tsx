import { computed, reduceMotion, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatAge, formatDuration, joinParts, tn } from "../../i18n/format";
import { agentOf, allThreads, approvals, hasApproval } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { AgentLogo } from "../../ui/AgentLogo";
import type { Tone } from "../../ui/styles";
import { HoverCard } from "../../ui/Menu";
import { Pressable } from "../../ui/Pressable";
import { Tip } from "../../ui/Tip";
import { breath, Txt } from "../../ui/Txt";
import { modelName } from "../../store/models";
import { agentName } from "../../shared/names";
import { crewExpanded, toggleCrewExpanded } from "../../shared/layout";
import { openSideChat } from "../../shared/panes";
import { isSideChat } from "./actions";
import { DetailRow, Divider, MoreNote, SectionHeader } from "./DetailsParts";
import { resultPreview } from "../thread/preview";
import { crewCounts, crewDuration, crewLooks, crewRows, crewState, type CrewRow, type CrewState } from "./crew";

const MAX_ROWS = 8;

type Member = CrewRow & { state: CrewState; branches: boolean };

function dotClass(state: CrewState): Record<string, boolean> {
  return Object.fromEntries(Object.entries(crewLooks).map(([key, look]) => [look.dot, key === state]));
}

function strongTone(state: CrewState): Tone {
  const tone = crewLooks[state].tone;
  return tone === "4" ? "3" : tone;
}

function agentKind(agentId: string, envId: string): string {
  return agentOf(agentId, envId)?.kind ?? agentId;
}

function sourceOf(thread: ThreadView): string {
  const agent = agentOf(thread.agentId, thread.envId);
  const name = agentName(thread.agentId, thread.envId);
  const withModel = thread.modelId ? t("sidebar.agentModel", { agent: name, model: modelName(agent, thread.modelId) }) : name;
  return thread.effort ? t("sidebar.agentModel", { agent: withModel, model: thread.effort }) : withModel;
}

function titleOf(thread: ThreadView): string {
  return thread.title || t("chip.subagent");
}

function previewOf(thread: ThreadView): string {
  return resultPreview((thread.delegationResult?.preview ?? "").trim()).text;
}

function timingOf(thread: ThreadView, full: boolean): string {
  const took = crewDuration(thread);
  if (took !== undefined) return full ? t("crew.took", { duration: formatDuration(took) }) : formatDuration(took);
  return formatAge(thread.createdAt, Date.now(), !full);
}

function Face(props: { agentId: string; envId: string; state: CrewState; size: "small" | "large" }) {
  return (
    <View
      class="relative shrink-0 items-center justify-center rounded-full border border-line-2 bg-raised"
      classList={{ "size-5": props.size === "small", "size-6": props.size === "large" }}
    >
      <AgentLogo kind={agentKind(props.agentId, props.envId)} size={props.size === "small" ? 12 : 14} pulse={props.state === "running"} />
      <View class="absolute -bottom-0.5 -right-0.5 size-2 rounded-full border border-raised" classList={dotClass(props.state)} />
    </View>
  );
}

function CrewBar(props: { members: Member[] }) {
  return (
    <View testID="crew-bar" class="h-1.5 w-16 shrink-0 flex-row gap-0.5">
      <Each of={props.members} key={(member) => member.thread.threadId}>
        {(member) => (
          <View
            class="h-full min-w-0.5 flex-1 rounded-full"
            classList={dotClass(member().state)}
            style={member().state === "running" && !reduceMotion() ? breath : undefined}
          />
        )}
      </Each>
    </View>
  );
}

function Rail(props: { on: boolean }) {
  return (
    <View class="relative w-6 shrink-0 self-stretch">
      <If when={props.on}>
        <View class="absolute bottom-0 left-1/2 top-0 w-px bg-dot" />
      </If>
    </View>
  );
}

function Elbow(props: { last: boolean; state: CrewState }) {
  const live = () => props.state === "running";
  const style = () => (live() && !reduceMotion() ? breath : undefined);
  return (
    <View class="relative w-6 shrink-0 self-stretch">
      <View class="absolute left-1/2 top-0 w-px bg-dot" classList={{ "bottom-1/2": props.last, "bottom-0": !props.last }} />
      <View class="absolute left-1/2 right-0.5 top-1/2 h-px" classList={{ "bg-dot": !live(), "bg-focus": live() }} style={style()} />
    </View>
  );
}

function MemberCard(props: { member: Member; waitingCount: number }) {
  const thread = () => props.member.thread;
  return (
    <>
      <Txt weight="medium" lines={2}>
        {titleOf(thread())}
      </Txt>
      <View class="flex-row items-center gap-1.5">
        <AgentLogo kind={agentKind(thread().agentId, thread().envId)} size={12} />
        <Txt size="small" tone="2" lines={1} shrink>
          {sourceOf(thread())}
        </Txt>
      </View>
      <View class="flex-row items-center gap-1.5">
        <View class="size-1.5 shrink-0 rounded-full" classList={dotClass(props.member.state)} />
        <Txt size="small" tone={strongTone(props.member.state)}>
          {props.member.state === "waiting" && props.waitingCount > 0 ? tn("crew.approvals", props.waitingCount) : crewLooks[props.member.state].label()}
        </Txt>
        <Txt size="small" tone="4" tabular>
          {timingOf(thread(), true)}
        </Txt>
      </View>
      <If when={previewOf(thread())}>
        {(text) => (
          <Txt size="small" tone="3" lines={3}>
            {text()}
          </Txt>
        )}
      </If>
      <Txt size="small" tone="4">
        {t("crew.openHint")}
      </Txt>
    </>
  );
}

function MemberRow(props: { member: Member }) {
  const open = signal(false);
  const thread = () => props.member.thread;
  const waitingCount = () => approvals().filter((approval) => approval.threadId === thread().threadId && approval.envId === thread().envId).length;
  const secondary = () => previewOf(thread()) || sourceOf(thread());
  const row = (
    <Pressable
      shape="row"
      label={joinParts([titleOf(thread()), crewLooks[props.member.state].label()])}
      testID={`details-session-${thread().threadId}`}
      onPress={() => {
        open.set(false);
        openSideChat(thread().threadId, thread().envId);
      }}
    >
      <View class="h-11 w-full flex-row items-center pl-2.5 pr-2.5">
        <Each of={props.member.rails}>{(on) => <Rail on={on()} />}</Each>
        <Elbow last={props.member.last} state={props.member.state} />
        <View class="relative h-full w-6 shrink-0 items-center justify-center">
          <Face agentId={thread().agentId} envId={thread().envId} state={props.member.state} size="large" />
          <If when={props.member.branches}>
            <View class="absolute bottom-0 left-1/2 top-[34px] w-px bg-dot" />
          </If>
        </View>
        <View class="min-w-0 flex-1 justify-center pl-2">
          <Txt tone="1" lines={1}>
            {titleOf(thread())}
          </Txt>
          <Txt size="small" tone="3" lines={1}>
            {secondary()}
          </Txt>
        </View>
        <View class="shrink-0 items-end justify-center pl-2">
          <Txt size="small" tone={crewLooks[props.member.state].tone} pulse={props.member.state === "running"}>
            {crewLooks[props.member.state].label()}
          </Txt>
          <Txt size="small" tone="4" tabular>
            {timingOf(thread(), false)}
          </Txt>
        </View>
      </View>
    </Pressable>
  );
  return (
    <HoverCard open={open()} onOpenChange={(value) => open.set(value)} placement="left" trigger={row}>
      <MemberCard member={props.member} waitingCount={waitingCount()} />
    </HoverCard>
  );
}

function LeadRow(props: { thread: ThreadView; state: CrewState }) {
  return (
    <View class="h-8 w-full flex-row items-center px-2.5" testID="crew-lead">
      <View class="relative h-full w-6 shrink-0 items-center justify-center">
        <Face agentId={props.thread.agentId} envId={props.thread.envId} state={props.state} size="large" />
        <View class="absolute bottom-0 left-1/2 top-7 w-px bg-dot" />
      </View>
      <View class="min-w-0 flex-1 pl-2">
        <Txt tone="2" lines={1}>
          {sourceOf(props.thread)}
        </Txt>
      </View>
      <Txt size="small" tone="4">
        {t("crew.lead")}
      </Txt>
    </View>
  );
}

export function Crew(props: { thread: ThreadView }) {
  const members = computed<Member[]>(() => {
    const rows = crewRows(props.thread, allThreads());
    return rows.map((row, index) => ({
      ...row,
      state: crewState(row.thread, hasApproval(row.thread)),
      branches: (rows[index + 1]?.depth ?? -1) > row.depth,
    }));
  });
  const counts = () => crewCounts(members().map((member) => member.state));
  const summary = () => joinParts(counts().map((entry) => crewLooks[entry.state].count(entry.count)));
  const headline = () => counts()[0];
  const open = () => crewExpanded();
  return (
    <If when={members().length > 0}>
      <Divider />
      <View class="w-full" testID="details-subagents">
        <SectionHeader
          icon="subagents"
          label={t("details.subagents")}
          accessibilityLabel={joinParts([t("details.subagents"), summary()])}
          testID="details-crew-toggle"
          open={open()}
          chevron
          tooltip={<Tip label={summary()} placement="left" />}
          onToggle={toggleCrewExpanded}
        >
          <If when={headline()}>
            {(entry) => (
              <Txt size="small" tone={strongTone(entry().state)} lines={1} shrink testID="crew-headline">
                {crewLooks[entry().state].count(entry().count)}
              </Txt>
            )}
          </If>
          <CrewBar members={members()} />
        </SectionHeader>
        <If when={open()}>
          <View class="w-full pb-0.5" testID="crew-tree">
            <LeadRow thread={props.thread} state={crewState(props.thread, hasApproval(props.thread))} />
            <Each of={members().slice(0, MAX_ROWS)} key={(member) => member.thread.threadId}>
              {(member) => <MemberRow member={member()} />}
            </Each>
            <If when={members().length > MAX_ROWS}>
              <MoreNote count={members().length - MAX_ROWS} />
            </If>
          </View>
        </If>
      </View>
    </If>
  );
}

export function SideChats(props: { thread: ThreadView }) {
  const chats = () =>
    allThreads().filter((candidate) => candidate.parentThreadId === props.thread.threadId && candidate.envId === props.thread.envId && !candidate.archived && isSideChat(candidate));
  return (
    <If when={chats().length > 0}>
      <Divider />
      <View class="px-2.5 pb-0.5 pt-1" testID="details-side-chats">
        <Txt size="small" tone="4">
          {t("details.sideChats")}
        </Txt>
      </View>
      <Each of={chats().slice(0, 6)} key={(child) => child.threadId}>
        {(child) => (
          <DetailRow
            icon="chat"
            label={child().title || t("sideChat.untitled")}
            testID={`details-session-${child().threadId}`}
            tooltip={t("details.openSideChat")}
            detail={
              <If when={hasApproval(child()) || child().busy}>
                <View class="size-1.5 shrink-0 rounded-full" classList={{ "bg-focus": hasApproval(child()), "bg-fg-3": !hasApproval(child()) }} />
              </If>
            }
            onPress={() => openSideChat(child().threadId, child().envId)}
          />
        )}
      </Each>
      <If when={chats().length > 6}>
        <MoreNote count={chats().length - 6} />
      </If>
    </If>
  );
}

