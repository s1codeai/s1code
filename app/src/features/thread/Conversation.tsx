import { computed, effect, List, Scroll, signal, untracked, View, type ListRef } from "nsh";
import { t } from "nsh/i18n";
import { EdgeFade } from "./EdgeFade";
import { isStewardThread, stewardOf } from "../../store/steward";
import { FloatingIconButton } from "../../ui/IconButton";
import { columnWidth, isNarrow } from "../../ui/layout";
import { Tip } from "../../ui/Tip";
import { watch } from "../../lib/reactive";
import { StewardBriefingCard, StewardOnboardingCard } from "../steward/StewardThreadViews";
import { isExpanded, lastToggled } from "./expanded";
import { AgentText } from "./AgentText";
import { Bubble } from "./Bubble";
import { WorktreeSetup } from "./WorktreeSetup";
import { PlanCard } from "./PlanCard";
import { activeAnchor, anchorsOf, NavRail, type Anchor } from "./NavRail";
import { subagentActive } from "./describe";
import { buildRows, type Gap, type Row } from "./rows";
import { scopedTestId, ThreadScopeContext, type ThreadScope } from "./scope";
import { SubagentGroup, SubagentRow } from "./Subagents";
import { ContextRule, ExploredStep, ItemStep, ThinkingStep, WorkedStep, WorkingStep } from "./Steps";

type RowOf<K extends Row["kind"]> = Extract<Row, { kind: K }>;

const pinSlack = 32;

function rowBody(scope: ThreadScope, kind: Row["kind"], row: () => Row) {
  let last = untracked(row);
  const as = <K extends Row["kind"]>() => {
    const value = row();
    if (value && value.kind === kind) last = value;
    return last as RowOf<K>;
  };
  switch (kind) {
    case "worktreeSetup":
      return <WorktreeSetup />;
    case "bubble":
      return <Bubble itemId={as<"bubble">().itemId} />;
    case "worked":
      return <WorkedStep rowKey={as<"worked">().key} itemIds={as<"worked">().itemIds} durationMs={as<"worked">().durationMs} arriving={as<"worked">().arriving} open={as<"worked">().open} />;
    case "delegation":
      return <SubagentRow value={scope.item(as<"delegation">().itemId)} rowKey={as<"delegation">().key} />;
    case "delegates":
      return <SubagentGroup rowKey={as<"delegates">().key} itemIds={as<"delegates">().itemIds} open={as<"delegates">().open} />;
    case "step":
      return <ItemStep itemId={as<"step">().itemId} nested={as<"step">().nested} tail={as<"step">().tail === true} />;
    case "explored":
      return <ExploredStep rowKey={as<"explored">().key} itemIds={as<"explored">().itemIds} open={as<"explored">().open} tail={as<"explored">().tail === true} />;
    case "text":
      return <AgentText itemId={as<"text">().itemId} footer={as<"text">().footer} />;
    case "plan":
      return <PlanCard itemId={as<"plan">().itemId} />;
    case "working":
      return <WorkingStep startedAt={as<"working">().startedAt} />;
    case "thinking":
      return <ThinkingStep />;
    case "rule":
      return <ContextRule itemId={as<"rule">().itemId} />;
    case "stewardBriefing":
      return <StewardBriefingCard itemId={as<"stewardBriefing">().itemId} />;
  }
}

function RowView(props: { scope: ThreadScope; row: () => Row; gutter: number }) {
  const kind = computed<Row["kind"]>((previous) => props.row()?.kind ?? previous ?? "working");
  const gap = computed<Gap>((previous) => props.row()?.gap ?? previous ?? 0);
  return (
    <View
      class="w-full self-center"
      style={{ maxWidth: columnWidth, paddingHorizontal: props.gutter, paddingTop: gap() }}
    >
      {() => rowBody(props.scope, kind(), props.row)}
    </View>
  );
}

export function Conversation(props: { gutter: number }) {
  const scope = ThreadScopeContext();
  let activeTurnId: string | undefined;
  const rows = computed(() => {
    const previousActive = activeTurnId;
    const turns = scope.turns();
    activeTurnId = turns.findLast((turn) => turn.endedAt == null)?.turnId;
    const timeline = buildRows({
      ids: scope.itemIds(),
      item: scope.itemForRowLayout,
      turns,
      previousActive,
      isToggled: (key) => isExpanded(scope.threadId(), key),
      delegationActive: subagentActive,
    });
    if (scope.thread()?.worktreeSetup) {
      const bubble = timeline.findIndex((row) => row.kind === "bubble");
      timeline.splice(bubble < 0 ? timeline.length : bubble + 1, 0, {
        kind: "worktreeSetup", key: "worktree-setup", gap: bubble < 0 ? 0 : 12,
      });
    }
    return timeline;
  });
  const anchors = computed(() => anchorsOf(rows()));
  const visible = signal<{ first: number; last: number }>({ first: 0, last: 0 });
  const away = signal(false);
  const above = signal(false);
  const below = signal(false);
  let list: ListRef | null = null;
  let pinned = true;
  let settling = false;
  let reading: { index: number; offset: number } | null = null;
  let lastScroll: { y: number; height: number } | null = null;
  const follow = signal(true);
  const pin = (next: boolean) => {
    pinned = next;
    follow.set(next);
  };
  const track = () => {
    void list?.measureScrollPosition().then((position) => {
      if (!settling) reading = position;
    });
  };
  let lastThread = untracked(scope.threadId);
  let lastBubble = untracked(() => rows().findLast((row) => row.kind === "bubble")?.key);
  effect(() => {
    const thread = scope.threadId();
    const bubble = rows().findLast((row) => row.kind === "bubble")?.key;
    if (thread !== lastThread) {
      lastThread = thread;
      lastScroll = null;
      above.set(false);
      below.set(false);
      away.set(false);
      pin(true);
    }
    if (bubble !== lastBubble) {
      lastBubble = bubble;
      pin(true);
    }
    void Promise.resolve().then(() => {
      if (pinned) list?.scrollToEnd({ animated: false });
      track();
    });
  });
  const seen = untracked(() => lastToggled()?.serial ?? 0);
  watch(lastToggled, (toggle) => {
    if (!toggle || toggle.serial <= seen || toggle.threadId !== scope.threadId()) return;
    const kept = reading;
    settling = true;
    pin(false);
    void list
      ?.measureScrollPosition()
      .then((after) => {
        const moved = kept && after && (after.index !== kept.index || Math.abs(after.offset - kept.offset) > 1);
        if (kept && moved) list?.scrollToIndex({ index: kept.index, viewOffset: -kept.offset, viewPosition: 0, animated: false });
        return list?.measureScrollPosition();
      })
      .finally(() => {
        settling = false;
      });
  });
  const jump = (anchor: Anchor) => list?.scrollToIndex({ index: anchor.index, animated: true, viewPosition: 0, viewOffset: 12 });
  const stewardThread = () => (scope.role === "main" && isStewardThread(scope.thread()) ? scope.thread() : undefined);
  const stewardSummary = () => {
    const thread = stewardThread();
    return thread ? stewardOf(thread.envId, thread.projectId) : undefined;
  };
  const showOnboarding = () => Boolean(stewardThread() && (rows().length === 0 || !stewardSummary()?.enabled));
  return (
    <View class="min-h-0 flex-1">
      <If
        when={stewardThread() && rows().length === 0 ? stewardThread() : undefined}
        else={
          <>
            <If when={showOnboarding() ? stewardThread() : undefined}>
              {(thread) => (
                <View class="w-full shrink-0 self-center pt-3" style={{ maxWidth: columnWidth, paddingHorizontal: props.gutter }}>
                  <StewardOnboardingCard thread={thread()} />
                </View>
              )}
            </If>
            <View class="relative min-h-0 flex-1">
              <List
                testID={scopedTestId(scope, "conversation")}
                ref={(node) => {
                  list = node;
                }}
                each={rows()}
                keyExtractor={(row) => row.key}
                maintainVisibleContentPosition={follow() ? { autoscrollToBottomThreshold: pinSlack } : undefined}
                estimatedItemSize={32}
                onLoadMoreAtStart={() => void scope.loadOlder()}
                onViewableItemsChange={({ viewableItems }) => {
                  if (viewableItems.length === 0) return;
                  const indexes = viewableItems.map((token) => token.index);
                  const first = Math.min(...indexes);
                  const last = Math.max(...indexes);
                  visible.set({ first, last });
                  if (first > 0) above.set(true);
                  if (last < rows().length - 1) below.set(true);
                  track();
                }}
                onScroll={(event) => {
                  const remaining = event.contentSize.height - event.offset.y - event.size.height;
                  const previous = lastScroll;
                  lastScroll = { y: event.offset.y, height: event.contentSize.height };
                  away.set(remaining > 240);
                  if (!settling) {
                    const scrolledUp = previous !== null && event.offset.y < previous.y - 1 && event.contentSize.height >= previous.height - 1;
                    if (remaining <= pinSlack) pin(true);
                    else if (scrolledUp) pin(false);
                    else if (pinned) list?.scrollToEnd({ animated: false });
                  }
                  above.set(event.offset.y > 1);
                  below.set(remaining > 1);
                  track();
                }}
                contentClass="pt-4 pb-6"
                class="flex-1"
              >
                {(row) => <RowView scope={scope} row={row} gutter={props.gutter} />}
              </List>
              <EdgeFade edge="top" visible={above()} testID={scopedTestId(scope, "fade-top")} />
              <EdgeFade edge="bottom" visible={below()} testID={scopedTestId(scope, "fade-bottom")} />
              <If when={scope.role === "main" && !isNarrow() && props.gutter >= 24}>
                <NavRail anchors={anchors()} active={activeAnchor(anchors(), visible().first, visible().last)} onJump={jump} />
              </If>
              <If when={away()}>
                <View class="absolute inset-x-0 bottom-2 z-20 items-center" style={{ pointerEvents: "box-none" }}>
                  <FloatingIconButton
                    icon="arrow-down"
                    iconSize={16}
                    label={t("thread.scrollToBottom")}
                    tooltip={<Tip label={t("thread.scrollToBottom")} placement="top" />}
                    onPress={() => {
                      pin(true);
                      list?.scrollToEnd({ animated: true });
                    }}
                    testID={scopedTestId(scope, "scroll-bottom")}
                  />
                </View>
              </If>
            </View>
          </>
        }
      >
        {(thread) => (
          <Scroll testID="steward-onboarding-scroll" class="min-h-0 flex-1" contentClass="py-6">
            <View class="w-full self-center" style={{ maxWidth: columnWidth, paddingHorizontal: props.gutter }}>
              <StewardOnboardingCard thread={thread()} />
            </View>
          </Scroll>
        )}
      </If>
    </View>
  );
}
