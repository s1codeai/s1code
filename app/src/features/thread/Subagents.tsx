import { previewLinkedThread } from "../environments/linkedView";
import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatElapsed, formatStamp, joinDots, joinParts, tn } from "../../i18n/format";
import { pending } from "../../lib/timers";
import { HoverCard } from "../../ui/Tip";
import { hostKey, approvals } from "../../store/session";
import type { ItemLayout, ItemView, ThreadView } from "../../store/types";
import { AgentLogo } from "../../ui/AgentLogo";
import { isNarrow } from "../../ui/layout";
import { ResultContext } from "../../ui/Result";
import { Markdown } from "../../ui/Markdown";
import { Txt } from "../../ui/Txt";
import { prefs } from "../settings/prefs";
import { agentKind, threadModelLabel } from "../../shared/models";
import { agentName } from "../../shared/names";
import { isExpanded, toggleExpanded } from "./expanded";
import { openSideChat } from "../../shared/panes";
import { threadImageResolver } from "./images";
import { childFor, childStatus, delegationStatus, type SubagentStatus } from "./describe";
import { resultPreview } from "./preview";
import { openLink } from "./open";
import { webLinks } from "./WebLinks";
import { ThreadScopeContext } from "./scope";
import { ObjectRow } from "./ObjectRow";
import { StepLine } from "./StepLine";
import { SubagentMenu } from "./SubagentMenu";

function providerId(fallbackAgentId: string, value?: ItemView, child?: ThreadView): string {
  return child?.agentId || value?.agentId || (value?.kind === "generic" ? fallbackAgentId : "") || "";
}

type Phase = "pending" | "live" | "settled";

const phases: Record<SubagentStatus, Phase> = {
  queued: "pending",
  dispatched: "pending",
  starting: "live",
  running: "live",
  waiting: "live",
  completed: "settled",
  failed: "settled",
  interrupted: "settled",
  cancelled: "settled",
};

const titleTones: Record<Phase, "1" | "2" | "3"> = { pending: "2", live: "1", settled: "3" };

function visibleStatus(value?: ItemLayout, child?: ThreadView) {
  if (value && approvals().some((approval) => approval.itemId === value.itemId)) return "waiting";
  return childStatus(value, child);
}

function SubagentHint(props: { title: string; status: string; tone: "warning" | "destructive" | "3" | "4"; live: boolean; since?: number; agent: string; envId: string; model: string; task: string; cloud: boolean }) {
  const now = signal(Date.now());
  if (props.live) pending().every(1000, () => now.set(Date.now()));
  const status = () => props.live && props.since ? joinDots([props.status, formatElapsed(now() - props.since)]) : props.status;
  return (
    <View testID="subagent-hint" class="min-w-0 gap-1 py-0.5">
      <View class="flex-row items-center gap-3">
        <Txt grow size="ui" weight="medium" lines={1}>{props.title}</Txt>
        <Txt testID="subagent-hint-status" size="small" tone={props.tone} lines={1} tabular>{status()}</Txt>
      </View>
      <View class="flex-row items-center gap-1.5">
        <AgentLogo kind={agentKind(props.agent, props.envId)} cloud={props.cloud} mono="3" size={14} />
        <Txt testID="subagent-hint-model" grow size="small" tone="2" lines={1}>{props.model}</Txt>
      </View>
      <If when={props.task}>
        <Txt testID="subagent-hint-task" size="small" tone="3" lines={2}>{props.task}</Txt>
      </If>
    </View>
  );
}

export function SubagentRow(props: { value?: ItemView; thread?: ThreadView; rowKey?: string; onNavigate?: () => void }) {
  const scope = ThreadScopeContext();
  const host = ResultContext();
  const child = computed(() => props.thread ?? (props.value && childFor(props.value)));
  const remote = () => props.value?.childEnvironmentId;
  const threadId = () => child()?.threadId ?? (remote() ? props.value?.childThreadId : undefined);
  const agentId = () => providerId(scope.thread()?.agentId ?? "", props.value, child());
  const envId = () => child()?.envId ?? remote() ?? scope.thread()?.envId ?? "";
  const cloud = () => child()?.cloud === true;
  const title = () => props.value?.target || child()?.title || agentName(agentId(), envId()) || tn("delegation.group", 1);
  const result = () => (props.value?.conclusion || child()?.delegationResult?.preview || props.value?.preview || "").trim();
  const preview = computed(() => resultPreview(result()));
  const secondary = () => preview().text || (agentName(agentId(), envId()) !== title() ? agentName(agentId(), envId()) : "");
  const status = computed(() => visibleStatus(props.value, child()));
  const label = () => delegationStatus(status());
  const phase = () => phases[status()];
  const localOpen = signal(false);
  const expandable = () => !threadId() && result().length > 0 && (preview().more || !isNarrow());
  const expanded = () => expandable() && (props.rowKey ? isExpanded(scope.threadId(), props.rowKey) : localOpen());
  const navigate = () => {
    const id = threadId();
    if (!id) {
      if (props.rowKey) toggleExpanded(scope.threadId(), props.rowKey);
      else localOpen.update((open) => !open);
      return;
    }
    const via = scope.envId();
    const envId = child()?.envId ?? remote() ?? via;
    if (!envId) return;
    if (via && previewLinkedThread(via, envId, id)) return;
    openSideChat(id, hostKey(envId));
    props.onNavigate?.();
  };
  const statusTone = () => {
    if (status() === "waiting") return "warning";
    if (label().tone === "destructive") return "destructive";
    return phase() === "live" ? "3" : "4";
  };
  const timestamp = () => child()?.delegationResult?.completedAt ?? props.value?.updatedAt ?? child()?.updatedAt;
  const finishedAt = () => (status() === "completed" ? timestamp() : undefined);
  const model = () => {
    const thread = child();
    return thread ? threadModelLabel(thread) : agentName(agentId(), envId());
  };
  const task = () => {
    const text = (props.value?.text ?? "").trim();
    return text && text !== title() ? text : "";
  };
  const hint = signal(false);
  const row = () => (
    <ObjectRow
      testID={`subagent-${props.value?.itemId ?? threadId()}`}
      mark={<AgentLogo kind={agentKind(agentId(), envId())} cloud={cloud()} size={16} mono={phase() === "settled" ? "4" : undefined} />}
      title={title()}
      tone={titleTones[phase()]}
      note={secondary()}
      noteTestID="subagent-result"
      meta={
        <If when={finishedAt()} else={<Txt size="step" tone={statusTone()} pulse={status() === "running" || status() === "starting"} lines={1}>{label().text}</Txt>}>
          {(stamp) => <Txt size="step" tone="4" lines={1} tabular>{formatStamp(stamp(), prefs().timeFormat)}</Txt>}
        </If>
      }
      label={joinParts([title(), label().text, ...(cloud() ? [t("agent.cloud")] : [])])}
      description={expanded() ? result() : secondary()}
      link={!!threadId()}
      open={expandable() ? expanded() : undefined}
      onPress={threadId() || expandable() ? navigate : undefined}
    >
      <View class="w-full pb-1 pt-1">
        <Markdown testID="subagent-result" size="small" text={result()} hostLinks={webLinks(child() ?? scope.selection(), "small")}
          onLinkPress={(url, modifiers) => openLink(url, modifiers, child() ?? scope.thread(), host)} resolveImage={threadImageResolver(envId(), threadId() ?? scope.threadId())} />
      </View>
    </ObjectRow>
  );
  const hinted = () => (
    <If when={!isNarrow()} else={row()}>
      <HoverCard dense size="large" placement="bottom" open={hint()} onOpenChange={(open) => hint.set(open)} trigger={row()}
        content={() => (
          <SubagentHint title={title()} status={label().text} tone={statusTone()} live={phase() !== "settled"}
            since={child()?.createdAt ?? props.value?.createdAt} agent={agentId()} envId={envId()} model={model()} task={task()} cloud={cloud()} />
        )} />
    </If>
  );
  return <If when={child()} else={hinted()}>{(thread) => <SubagentMenu thread={thread()} result={result} trigger={hinted()} />}</If>;
}

export function SubagentGroup(props: { rowKey: string; itemIds: string[]; open: boolean }) {
  const scope = ThreadScopeContext();
  const progress = computed(() => {
    const counts = new Map<SubagentStatus, number>();
    for (const id of props.itemIds) {
      const value = scope.layout(id);
      if (!value) continue;
      const status = visibleStatus(value, childFor(value));
      counts.set(status, (counts.get(status) ?? 0) + 1);
    }
    return joinParts(Array.from(counts, ([status, count]) =>
      t("delegation.statusCount", { count, status: delegationStatus(status).text })));
  });
  return (
    <StepLine
      testID="subagent-group"
      text={{ verb: tn("delegation.group", props.itemIds.length), trailer: props.open ? undefined : progress(), live: false, expandable: true }}
      open={props.open}
      onToggle={() => toggleExpanded(scope.threadId(), props.rowKey)}
    />
  );
}
