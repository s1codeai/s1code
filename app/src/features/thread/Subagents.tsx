import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatStamp, joinParts, tn } from "../../i18n/format";
import { approvals } from "../../store/session";
import type { ItemView, ThreadView } from "../../store/types";
import { AgentLogo } from "../../ui/AgentLogo";
import { isNarrow } from "../../ui/layout";
import { Markdown } from "../../ui/Markdown";
import { Txt } from "../../ui/Txt";
import { prefs } from "../settings/prefs";
import { agentKind } from "../../shared/models";
import { agentName } from "../../shared/names";
import { isExpanded, toggleExpanded } from "./expanded";
import { openSideChat } from "../../shared/panes";
import { threadImageResolver } from "./images";
import { childFor, childStatus, delegationStatus, type SubagentStatus } from "./describe";
import { resultPreview } from "./preview";
import { openLink } from "./open";
import { remoteLinks } from "./WebLinks";
import { ThreadScopeContext } from "./scope";
import { ObjectRow } from "./ObjectRow";
import { StepLine } from "./StepLine";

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

function visibleStatus(value?: ItemView, child?: ThreadView) {
  if (value && approvals().some((approval) => approval.itemId === value.itemId)) return "waiting";
  return childStatus(value, child);
}

export function SubagentRow(props: { value?: ItemView; thread?: ThreadView; rowKey?: string; onNavigate?: () => void }) {
  const scope = ThreadScopeContext();
  const child = computed(() => props.thread ?? (props.value && childFor(props.value)));
  const threadId = () => child()?.threadId;
  const agentId = () => providerId(scope.thread()?.agentId ?? "", props.value, child());
  const envId = () => child()?.envId ?? scope.thread()?.envId ?? "";
  const title = () => props.value?.target || child()?.title || agentName(agentId(), envId()) || tn("delegation.group", 1);
  const result = () => (props.value?.conclusion || child()?.delegationResult?.preview || props.value?.preview || "").trim();
  const preview = computed(() => resultPreview(result()));
  const secondary = () => preview().text || (agentName(agentId(), envId()) !== title() ? agentName(agentId(), envId()) : "");
  const status = () => visibleStatus(props.value, child());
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
    const envId = child()?.envId ?? scope.envId();
    if (!envId) return;
    openSideChat(id, envId);
    props.onNavigate?.();
  };
  const statusTone = () => {
    if (status() === "waiting") return "warning";
    if (label().tone === "destructive") return "destructive";
    return phase() === "live" ? "3" : "4";
  };
  const timestamp = () => child()?.delegationResult?.completedAt ?? props.value?.updatedAt ?? child()?.updatedAt;
  const finishedAt = () => (status() === "completed" ? timestamp() : undefined);
  return (
    <ObjectRow
      testID={`subagent-${props.value?.itemId ?? threadId()}`}
      mark={<AgentLogo kind={agentKind(agentId(), envId())} size={16} mono={phase() === "settled" ? "4" : undefined} />}
      title={title()}
      tone={titleTones[phase()]}
      note={secondary()}
      noteTestID="subagent-result"
      meta={
        <If when={finishedAt()} else={<Txt size="step" tone={statusTone()} pulse={status() === "running" || status() === "starting"} lines={1}>{label().text}</Txt>}>
          {(stamp) => <Txt size="step" tone="4" lines={1} tabular>{formatStamp(stamp(), prefs().timeFormat)}</Txt>}
        </If>
      }
      label={joinParts([title(), label().text])}
      description={expanded() ? result() : secondary()}
      link={!!threadId()}
      open={expandable() ? expanded() : undefined}
      onPress={threadId() || expandable() ? navigate : undefined}
    >
      <View class="w-full pb-1 pt-1">
        <Markdown testID="subagent-result" size="small" text={result()} hostLinks={remoteLinks(child() ?? scope.selection())}
          onLinkPress={(url, modifiers) => openLink(url, modifiers, child() ?? scope.thread())} resolveImage={threadImageResolver(envId(), threadId() ?? scope.threadId())} />
      </View>
    </ObjectRow>
  );
}

export function SubagentGroup(props: { rowKey: string; itemIds: string[]; open: boolean }) {
  const scope = ThreadScopeContext();
  const values = () => props.itemIds.map((id) => scope.item(id)).filter((value): value is ItemView => !!value);
  const progress = () => {
    const counts = new Map<SubagentStatus, number>();
    for (const value of values()) {
      const status = visibleStatus(value, childFor(value));
      counts.set(status, (counts.get(status) ?? 0) + 1);
    }
    return joinParts(Array.from(counts, ([status, count]) =>
      t("delegation.statusCount", { count, status: delegationStatus(status).text })));
  };
  return (
    <StepLine
      testID="subagent-group"
      text={{ verb: tn("delegation.group", props.itemIds.length), trailer: props.open ? undefined : progress(), live: false, expandable: true }}
      disclosure
      open={props.open}
      onToggle={() => toggleExpanded(scope.threadId(), props.rowKey)}
    />
  );
}
