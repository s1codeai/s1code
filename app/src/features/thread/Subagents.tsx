import { computed, View } from "nsh";
import { t } from "nsh/i18n";
import { formatStamp, joinParts, tn } from "../../i18n/format";
import { agents, approvals, currentEnvId, currentThread, currentThreadId, item, openThread, type ItemView, type ThreadView } from "../../store/client";
import { AgentLogo } from "../../ui/AgentLogo";
import { Icon } from "../../ui/Icon";
import { Txt } from "../../ui/Txt";
import { prefs } from "../settings/prefs";
import { agentName } from "../shell/names";
import { isExpanded, toggleExpanded } from "../shell/state";
import { childFor, childStatus, delegationStatus, type SubagentStatus } from "./describe";
import { Note } from "./DetailBox";
import { itemKey } from "./rows";

function providerId(value?: ItemView, child?: ThreadView): string {
  return child?.agentId || value?.agentId || (value?.kind === "generic" ? currentThread()?.agentId : "") || "";
}

function Avatar(props: { agentId: string; status?: SubagentStatus; compact?: boolean }) {
  const kind = () => agents().find((entry) => entry.agentId === props.agentId)?.kind ?? props.agentId;
  return (
    <View class="relative shrink-0 items-center justify-center rounded-full border border-line-1 bg-background" classList={{ "size-6": !props.compact, "size-4": props.compact }}>
      <AgentLogo kind={kind()} size={props.compact ? 12 : 16} />
      <If when={props.status}>
        <View
          class="absolute -bottom-px -right-px size-2 rounded-full border border-background"
          classList={{
            "bg-success": props.status === "completed",
            "bg-warning": props.status === "waiting",
            "bg-destructive": props.status === "failed" || props.status === "interrupted",
            "bg-focus": props.status === "running" || props.status === "starting",
            "bg-dot": props.status === "cancelled" || props.status === "queued" || props.status === "dispatched",
          }}
        />
      </If>
    </View>
  );
}

function visibleStatus(value?: ItemView, child?: ThreadView) {
  if (value && approvals().some((approval) => approval.itemId === value.itemId)) return "waiting";
  return childStatus(value, child);
}

export function SubagentRow(props: { value?: ItemView; thread?: ThreadView; onNavigate?: () => void }) {
  const child = computed(() => props.thread ?? (props.value && childFor(props.value)));
  const threadId = () => child()?.threadId;
  const agentId = () => providerId(props.value, child());
  const title = () => props.value?.target || child()?.title || agentName(agentId()) || tn("delegation.group", 1);
  const result = () => (props.value?.conclusion || child()?.delegationResult?.preview || props.value?.preview || "").trim();
  const secondary = () => result().split(/\r?\n/, 1)[0] || agentName(agentId());
  const status = () => visibleStatus(props.value, child());
  const label = () => delegationStatus(status());
  const key = () => itemKey(props.value?.itemId ?? "");
  const expanded = () => !threadId() && isExpanded(currentThreadId(), key());
  const interactive = () => !!threadId() || !!result();
  const navigate = () => {
    const id = threadId();
    if (!id) return toggleExpanded(currentThreadId(), key());
    openThread(id, child()?.envId ?? currentEnvId() ?? undefined);
    props.onNavigate?.();
  };
  const timestamp = () => child()?.delegationResult?.completedAt ?? props.value?.updatedAt ?? child()?.updatedAt;
  return (
    <View class="w-full">
      <View
        testID={`subagent-${props.value?.itemId ?? threadId()}`}
        class="min-h-11 w-full flex-row items-center gap-2 rounded-md py-1"
        classList={{ "cursor-pointer hover:bg-surface-2 focus-visible:ring-2 focus-visible:ring-focus": interactive() }}
        role={interactive() ? "button" : undefined}
        focusable={interactive()}
        accessibilityLabel={joinParts([title(), label().text])}
        accessibilityState={interactive() && !threadId() ? { expanded: expanded() } : undefined}
        onPress={interactive() ? navigate : undefined}
      >
        <Avatar agentId={agentId()} status={status()} />
        <View class="min-w-0 flex-1">
          <Txt size="ui" weight="semibold" lines={1}>{title()}</Txt>
          <If when={secondary()}>
            {(summary) => <Txt size="small" tone="3" lines={1}>{summary()}</Txt>}
          </If>
        </View>
        <View class="shrink-0 items-end">
          <Txt size="small" tone={status() === "waiting" ? "warning" : label().tone === "destructive" ? "destructive" : "3"}>{label().text}</Txt>
          <If when={timestamp()}>
            {(stamp) => <Txt size="small" tone="4" tabular>{formatStamp(stamp(), prefs().timeFormat)}</Txt>}
          </If>
        </View>
        <View class="w-3 shrink-0 items-center">
          <If when={interactive()}>
            <Icon name={expanded() ? "chevron-down" : "chevron-right"} size={12} tone="4" />
          </If>
        </View>
      </View>
      <If when={expanded() && result()}>
        {(full) => <Note><Txt size="small" tone="2">{full()}</Txt></Note>}
      </If>
    </View>
  );
}

export function SubagentGroup(props: { rowKey: string; itemIds: string[]; open: boolean }) {
  const values = () => props.itemIds.map((id) => item(id)).filter((value): value is ItemView => !!value);
  const title = () => tn("delegation.group", props.itemIds.length);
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
    <View
      testID="subagent-group"
      role="button"
      focusable
      accessibilityLabel={joinParts([title(), progress()])}
      accessibilityState={{ expanded: props.open }}
      class="min-h-11 w-full cursor-pointer flex-row items-center gap-2 rounded-md py-1 hover:bg-surface-2 focus-visible:ring-2 focus-visible:ring-focus"
      onPress={() => toggleExpanded(currentThreadId(), props.rowKey)}
    >
      <View class="relative size-6 shrink-0">
        <Each of={values().slice(0, 2)} key={(value) => value.itemId}>
          {(value, index) => (
            <View class="absolute" classList={{ "left-0 top-0": index() === 0, "bottom-0 right-0": index() !== 0 }}>
              <Avatar agentId={providerId(value(), childFor(value()))} compact />
            </View>
          )}
        </Each>
      </View>
      <View class="min-w-0 flex-1">
        <Txt size="ui" weight="medium" lines={1}>{title()}</Txt>
        <Txt size="small" tone="3" lines={1}>{progress()}</Txt>
      </View>
      <Icon name={props.open ? "chevron-down" : "chevron-right"} size={12} tone="4" />
    </View>
  );
}
