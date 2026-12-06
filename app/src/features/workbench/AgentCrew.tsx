import { computed, reduceMotion, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatAge, formatDuration, joinParts, tn } from "../../i18n/format";
import { agents, allThreads, approvals } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { AgentLogo } from "../../ui/AgentLogo";
import { Icon } from "../../ui/Icon";
import type { Tone } from "../../ui/styles";
import { HoverCard } from "../../ui/Menu";
import { Pressable } from "../../ui/Pressable";
import { Tip } from "../../ui/Tip";
import { breath, Txt } from "../../ui/Txt";
import { modelName } from "../settings/common";
import { agentName } from "../../shared/names";
import { crewExpanded, toggleCrewExpanded } from "../../shared/layout";
import { openSideChat } from "../../shared/panes";
import { resultPreview } from "../thread/preview";
import { crewCounts, crewDuration, crewRows, crewState, type CrewRow, type CrewState } from "./crew";

const MAX_ROWS = 8;

type Member = CrewRow & { state: CrewState; branches: boolean };

function dotClass(state: CrewState): Record<string, boolean> {
  return {
    "bg-focus": state === "running",
    "bg-warning": state === "waiting",
    "bg-destructive": state === "failed",
    "bg-success": state === "done",
    "bg-fg-4": state === "stopped",
    "bg-dot": state === "idle",
  };
}

function stateTone(state: CrewState): Tone {
  if (state === "waiting") return "warning";
  if (state === "failed") return "destructive";
  if (state === "running") return "2";
  return "4";
}

function stateLabel(state: CrewState): string {
  switch (state) {
    case "running":
      return t("crew.state.running");
    case "waiting":
      return t("crew.state.waiting");
    case "failed":
      return t("crew.state.failed");
    case "done":
      return t("crew.state.done");
    case "stopped":
      return t("crew.state.stopped");
    default:
      return t("crew.state.idle");
  }
}

function countLabel(state: CrewState, count: number): string {
  switch (state) {
    case "running":
      return t("crew.count.running", { count });
    case "waiting":
      return t("crew.count.waiting", { count });
    case "failed":
      return t("crew.count.failed", { count });
    case "done":
      return t("crew.count.done", { count });
    case "stopped":
      return t("crew.count.stopped", { count });
    default:
      return t("crew.count.idle", { count });
  }
}

function kindOf(agentId: string): string {
  return agents().find((agent) => agent.agentId === agentId)?.kind ?? agentId;
}

function sourceOf(thread: ThreadView): string {
  const agent = agents().find((entry) => entry.agentId === thread.agentId);
  const name = agentName(thread.agentId);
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

function Face(props: { agentId: string; state: CrewState; size: "small" | "large" }) {
  return (
    <View
      class="relative shrink-0 items-center justify-center rounded-full border border-line-2 bg-raised"
      classList={{ "size-5": props.size === "small", "size-6": props.size === "large" }}
    >
      <AgentLogo kind={kindOf(props.agentId)} size={props.size === "small" ? 12 : 14} pulse={props.state === "running"} />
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
        <AgentLogo kind={kindOf(thread().agentId)} size={12} />
        <Txt size="small" tone="2" lines={1} shrink>
          {sourceOf(thread())}
        </Txt>
      </View>
      <View class="flex-row items-center gap-1.5">
        <View class="size-1.5 shrink-0 rounded-full" classList={dotClass(props.member.state)} />
        <Txt size="small" tone={stateTone(props.member.state) === "4" ? "3" : stateTone(props.member.state)}>
          {props.member.state === "waiting" && props.waitingCount > 0 ? tn("crew.approvals", props.waitingCount) : stateLabel(props.member.state)}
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
      label={joinParts([titleOf(thread()), stateLabel(props.member.state)])}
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
          <Face agentId={thread().agentId} state={props.member.state} size="large" />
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
          <Txt size="small" tone={stateTone(props.member.state)} pulse={props.member.state === "running"}>
            {stateLabel(props.member.state)}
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
        <Face agentId={props.thread.agentId} state={props.state} size="large" />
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
  const waiting = (thread: ThreadView) => approvals().some((approval) => approval.threadId === thread.threadId && approval.envId === thread.envId);
  const members = computed<Member[]>(() => {
    const rows = crewRows(props.thread, allThreads());
    return rows.map((row, index) => ({
      ...row,
      state: crewState(row.thread, waiting(row.thread)),
      branches: (rows[index + 1]?.depth ?? -1) > row.depth,
    }));
  });
  const counts = () => crewCounts(members().map((member) => member.state));
  const summary = () => joinParts(counts().map((entry) => countLabel(entry.state, entry.count)));
  const headline = () => counts()[0];
  const open = () => crewExpanded();
  return (
    <If when={members().length > 0}>
      <View class="mx-1 my-1 h-px bg-line-1" />
      <View class="w-full" testID="details-subagents">
        <Pressable
          shape="row"
          label={joinParts([t("details.subagents"), summary()])}
          testID="details-crew-toggle"
          expanded={open()}
          tooltip={<Tip label={summary()} placement="left" />}
          onPress={toggleCrewExpanded}
        >
          <View class="h-8 w-full flex-row items-center gap-1.5 px-2.5">
            <View class="mr-1 shrink-0">
              <Icon name="subagents" size={14} tone="3" hoverTone="1" />
            </View>
            <Txt tone="2" hoverTone="1">
              {t("details.subagents")}
            </Txt>
            <Icon name={open() ? "chevron-down" : "chevron-right"} size={12} tone="4" />
            <View class="flex-1" />
            <If when={headline()}>
              {(entry) => (
                <Txt size="small" tone={stateTone(entry().state) === "4" ? "3" : stateTone(entry().state)} lines={1} shrink testID="crew-headline">
                  {countLabel(entry().state, entry().count)}
                </Txt>
              )}
            </If>
            <CrewBar members={members()} />
          </View>
        </Pressable>
        <If when={open()}>
          <View class="w-full pb-0.5" testID="crew-tree">
            <LeadRow thread={props.thread} state={crewState(props.thread, waiting(props.thread))} />
            <Each of={members().slice(0, MAX_ROWS)} key={(member) => member.thread.threadId}>
              {(member) => <MemberRow member={member()} />}
            </Each>
            <If when={members().length > MAX_ROWS}>
              <View class="px-2.5 py-1">
                <Txt size="small" tone="4">
                  {tn("details.moreSessions", members().length - MAX_ROWS)}
                </Txt>
              </View>
            </If>
          </View>
        </If>
      </View>
    </If>
  );
}
