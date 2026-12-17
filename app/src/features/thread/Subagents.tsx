import { computed, signal, View, type PressEvent } from "nsh";
import { t } from "nsh/i18n";
import { formatStamp, joinParts, tn } from "../../i18n/format";
import { approvals } from "../../store/session";
import type { ItemView, ThreadView } from "../../store/types";
import { AgentLogo } from "../../ui/AgentLogo";
import { Icon } from "../../ui/Icon";
import { Markdown } from "../../ui/Markdown";
import { Txt } from "../../ui/Txt";
import { prefs } from "../settings/prefs";
import { agentKind } from "../../shared/models";
import { agentName } from "../../shared/names";
import { isExpanded, toggleExpanded } from "./expanded";
import { Chevron } from "../../ui/motion";
import { selectionCursor } from "../../ui/selectionCursor";
import { openSideChat } from "../../shared/panes";
import { threadImageResolver } from "./images";
import { childFor, childStatus, delegationStatus, type SubagentStatus } from "./describe";
import { resultPreview } from "./preview";
import { openLink } from "./open";
import { remoteLinks } from "./WebLinks";
import { ThreadScopeContext } from "./scope";
import { focusRing, rowHover } from "../../ui/styles";

function providerId(fallbackAgentId: string, value?: ItemView, child?: ThreadView): string {
  return child?.agentId || value?.agentId || (value?.kind === "generic" ? fallbackAgentId : "") || "";
}

const statusDots: Record<SubagentStatus, string> = {
  completed: "bg-success",
  waiting: "bg-warning",
  failed: "bg-destructive",
  interrupted: "bg-destructive",
  running: "bg-focus",
  starting: "bg-focus",
  cancelled: "bg-dot",
  queued: "bg-dot",
  dispatched: "bg-dot",
};

function Avatar(props: { agentId: string; envId: string; status?: SubagentStatus; compact?: boolean }) {
  const kind = () => agentKind(props.agentId, props.envId);
  return (
    <View class="relative shrink-0 items-center justify-center rounded-full border border-line-1 bg-background" classList={{ "size-6": !props.compact, "size-4": props.compact }}>
      <AgentLogo kind={kind()} size={props.compact ? 12 : 16} />
      <If when={props.status}>
        {(status) => <View class={`absolute -bottom-px -right-px size-2 rounded-full border border-background ${statusDots[status()]}`} />}
      </If>
    </View>
  );
}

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
  const truncated = () => preview().more;
  const status = () => visibleStatus(props.value, child());
  const label = () => delegationStatus(status());
  const localOpen = signal(false);
  const expandable = () => !threadId() && truncated();
  const expanded = () => expandable() && (props.rowKey ? isExpanded(scope.threadId(), props.rowKey) : localOpen());
  const interactive = () => !!threadId() || truncated();
  const cursor = selectionCursor();
  const navigate = (event: PressEvent) => {
    const id = threadId();
    if (!id) {
      if (props.rowKey) toggleExpanded(scope.threadId(), props.rowKey);
      else localOpen.update((open) => !open);
      return;
    }
    const envId = child()?.envId ?? scope.envId();
    if (!envId) return;
    cursor.confirm(event);
    openSideChat(id, envId);
    props.onNavigate?.();
  };
  const role = () => {
    if (threadId()) return "link";
    return interactive() ? "button" : undefined;
  };
  const statusTone = () => {
    if (status() === "waiting") return "warning";
    return label().tone === "destructive" ? "destructive" : "3";
  };
  const timestamp = () => child()?.delegationResult?.completedAt ?? props.value?.updatedAt ?? child()?.updatedAt;
  return (
    <View
      testID={`subagent-${props.value?.itemId ?? threadId()}`}
      class="min-h-11 w-full flex-row items-start gap-2 rounded-(--radius-row) py-1 pr-2"
      classList={{
        [`${rowHover} ${focusRing}`]: interactive(),
        "cursor-pointer": interactive() && !cursor.resting(),
        "cursor-default": cursor.resting(),
      }}
      role={role()}
      focusable={interactive()}
      accessibilityLabel={joinParts([title(), label().text])}
      accessibilityDescription={expanded() ? result() : secondary()}
      accessibilityState={interactive() && !threadId() ? { expanded: expanded() } : undefined}
      onPress={interactive() ? navigate : undefined}
      onMouseEnter={cursor.enter}
      onMouseMove={cursor.move()}
      onMouseLeave={cursor.leave}
    >
      <View class="h-9 justify-center"><Avatar agentId={agentId()} envId={envId()} status={status()} /></View>
      <View class="min-h-9 min-w-0 flex-1 justify-center">
        <Txt size="ui" weight="medium" lines={1}>{title()}</Txt>
        <If when={secondary()}>
          {(summary) => (
            <If
              when={expanded()}
              else={<Txt testID="subagent-result" size="small" tone="3" inFlow={expandable()} lines={interactive() ? 1 : undefined}>{summary()}</Txt>}
            >
              <Markdown testID="subagent-result" size="small" text={result()} hostLinks={remoteLinks(child() ?? scope.selection())}
                onLinkPress={(url, modifiers) => openLink(url, modifiers, child() ?? scope.thread())} resolveImage={threadImageResolver(envId(), threadId() ?? scope.threadId())} />
            </If>
          )}
        </If>
      </View>
      <View class="min-h-9 shrink-0 items-end justify-center">
        <Txt size="small" tone={statusTone()}>{label().text}</Txt>
        <If when={timestamp()}>
          {(stamp) => <Txt size="small" tone="4" tabular>{formatStamp(stamp(), prefs().timeFormat)}</Txt>}
        </If>
      </View>
      <View class="h-9 w-3.5 shrink-0 items-center justify-center">
        <If when={interactive()}>
          <If when={threadId()} else={<Chevron open={expanded()} size={14} tone="4" />}>
            <Icon name="chevron-right" size={14} tone="4" />
          </If>
        </If>
      </View>
    </View>
  );
}

export function SubagentGroup(props: { rowKey: string; itemIds: string[]; open: boolean }) {
  const scope = ThreadScopeContext();
  const values = () => props.itemIds.map((id) => scope.item(id)).filter((value): value is ItemView => !!value);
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
      accessibilityLabel={props.open ? title() : joinParts([title(), progress()])}
      accessibilityState={{ expanded: props.open }}
      class={`min-h-11 w-full cursor-pointer flex-row items-center gap-2 rounded-(--radius-row) py-1 pr-2 ${rowHover} ${focusRing}`}
      onPress={() => toggleExpanded(scope.threadId(), props.rowKey)}
    >
      <View class="relative size-6 shrink-0 items-center justify-center">
        <If when={props.open} else={
          <Each of={values().slice(0, 2)} key={(value) => value.itemId}>
            {(value, index) => (
              <View class="absolute" classList={{ "left-0 top-0": index() === 0, "bottom-0 right-0": index() !== 0 }}>
                <Avatar agentId={providerId(scope.thread()?.agentId ?? "", value(), childFor(value()))} envId={childFor(value())?.envId ?? scope.thread()?.envId ?? ""} compact />
              </View>
            )}
          </Each>
        }>
          <Icon name="subagents" size={16} tone="3" />
        </If>
      </View>
      <View class="min-w-0 flex-1 flex-row items-center gap-2">
        <Txt size="ui" weight="medium" lines={1}>{title()}</Txt>
        <If when={!props.open}>
          <Txt size="small" tone="3" lines={1} shrink>{progress()}</Txt>
        </If>
      </View>
      <View class="w-3.5 shrink-0 items-center justify-center">
        <Chevron open={props.open} size={14} tone="4" />
      </View>
    </View>
  );
}
