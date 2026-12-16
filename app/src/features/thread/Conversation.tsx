import { computed, effect, List, signal, untracked, View, type ListRef } from "nsh";
import { t } from "nsh/i18n";
import { Pop } from "../../ui/motion";
import { EdgeFade } from "./EdgeFade";
import { FloatingIconButton } from "../../ui/IconButton";
import { Button } from "../../ui/Button";
import { columnWidth, isNarrow, readingGutter } from "../../ui/layout";
import { menuSheetShown } from "../../ui/Menu";
import { Tip } from "../../ui/Tip";
import { errorStatus, StatusLine } from "../../ui/Status";
import { watch } from "../../lib/reactive";
import { isExpanded, lastToggled } from "./expanded";
import { AgentText } from "./AgentText";
import { Bubble } from "./Bubble";
import { WorktreeSetup } from "./WorktreeSetup";
import { PlanCard } from "./PlanCard";
import { HtmlRenderBlock } from "./HtmlRenderBlock";
import { activeAnchor, anchorsOf, NavRail, type Anchor } from "./NavRail";
import { subagentActive } from "./describe";
import { buildRows, type Gap, type Row } from "./rows";
import { scopedTestId, ThreadScopeContext, type ThreadScope } from "./scope";
import { SubagentGroup, SubagentRow } from "./Subagents";
import { ContextRule, ExploredStep, ItemStep, ThinkingStep, WorkedStep, WorkingStep } from "./Steps";

type RowOf<K extends Row["kind"]> = Extract<Row, { kind: K }>;

const pinSlack = 32;
const prefetchScreens = 1.25;

type ScrollSample = { y: number; remaining: number; at: number; nearStart: boolean };

function historySample(y: number, height: number, content: number, previous: ScrollSample | null): ScrollSample {
  const at = Date.now();
  const extent = Math.max(0, content - height);
  const elapsed = previous ? at - previous.at : 0;
  const speed = previous && elapsed >= 8 && elapsed < 400 ? Math.max(0, (previous.y - y) * 1000 / elapsed) : 0;
  const lead = Math.max(700, height * prefetchScreens) + speed * 0.6;
  const distance = Math.min(lead, Math.max(2400, height * 3), extent * 0.65);
  return { y, at, remaining: extent - y, nearStart: y <= distance };
}

function historyLabel(history: NonNullable<ReturnType<ThreadScope["history"]>>) {
  if (history.load.busy()) return t("thread.loadingEarlier");
  return history.failed() ? t("thread.retryEarlier") : t("thread.loadEarlier");
}

function rowBody(scope: ThreadScope, kind: Row["kind"], row: () => Row, fresh: (key: string) => boolean) {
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
      return <Bubble itemId={as<"bubble">().itemId} rowKey={as<"bubble">().key} fresh={fresh} />;
    case "worked":
      return <WorkedStep rowKey={as<"worked">().key} itemIds={as<"worked">().itemIds} durationMs={as<"worked">().durationMs} open={as<"worked">().open} />;
    case "delegation":
      return <SubagentRow value={scope.item(as<"delegation">().itemId)} rowKey={as<"delegation">().key} />;
    case "delegates":
      return <SubagentGroup rowKey={as<"delegates">().key} itemIds={as<"delegates">().itemIds} open={as<"delegates">().open} />;
    case "step":
      return <ItemStep itemId={as<"step">().itemId} nested={as<"step">().nested} tail={as<"step">().tail === true} />;
    case "explored":
      return <ExploredStep rowKey={as<"explored">().groupKey} itemIds={as<"explored">().itemIds} open={as<"explored">().open} tail={as<"explored">().tail === true} />;
    case "text":
      return <AgentText itemId={as<"text">().itemId} footer={as<"text">().footer} />;
    case "plan":
      return <PlanCard itemId={as<"plan">().itemId} />;
    case "render":
      return <HtmlRenderBlock itemId={as<"render">().itemId} />;
    case "working":
      return <WorkingStep startedAt={as<"working">().startedAt} />;
    case "thinking":
      return <ThinkingStep />;
    case "rule":
      return <ContextRule itemId={as<"rule">().itemId} />;
  }
}

function RowView(props: { scope: ThreadScope; row: () => Row; spaceAfter: Gap; fresh: (key: string) => boolean }) {
  const kind = computed<Row["kind"]>((previous) => props.row()?.kind ?? previous ?? "working");
  return (
    <View
      class={`w-full self-center ${readingGutter}`}
      style={{ maxWidth: columnWidth, paddingBottom: props.spaceAfter }}
    >
      {() => rowBody(props.scope, kind(), props.row, props.fresh)}
    </View>
  );
}

export function Conversation() {
  const scope = ThreadScopeContext();
  const hasSetup = computed(() => Boolean(scope.thread()?.worktreeSetup));
  const rows = computed(() => {
    const turns = scope.turns();
    const timeline = buildRows({
      ids: scope.itemIds(),
      item: scope.itemForRowLayout,
      turns,
      isToggled: (key) => isExpanded(scope.threadId(), key),
      delegationActive: subagentActive,
    });
    if (hasSetup()) {
      const bubble = timeline.findIndex((row) => row.kind === "bubble");
      timeline.splice(bubble < 0 ? timeline.length : bubble + 1, 0, {
        kind: "worktreeSetup", key: "worktree-setup", gap: bubble < 0 ? 0 : 12,
      });
    }
    return timeline;
  });
  const anchors = computed(() => anchorsOf(rows()));
  const bubbleKeys = () => untracked(rows).filter((row) => row.kind === "bubble").map((row) => row.key);
  let sent = { thread: untracked(scope.selection), loaded: untracked(rows).length > 0, keys: new Set(bubbleKeys()) };
  watch(() => [scope.selection(), rows()] as const, ([thread, list]) => {
    if (thread !== sent.thread || !sent.loaded) sent = { thread, loaded: list.length > 0, keys: new Set(bubbleKeys()) };
  });
  const fresh = (key: string) => {
    if (untracked(scope.selection) !== sent.thread || !sent.loaded || sent.keys.has(key)) return false;
    sent.keys.add(key);
    const last = untracked(rows).findLast((row) => row.kind === "bubble");
    return last?.key === key && last.itemId === untracked(scope.itemIds).at(-1);
  };
  const visible = signal<{ first: number; last: number }>({ first: 0, last: 0 });
  const active = computed(() => activeAnchor(anchors(), visible().first, visible().last));
  const away = signal(false);
  const above = signal(false);
  const below = signal(false);
  let list: ListRef | null = null;
  let pinned = true;
  let settling = false;
  let reading: { index: number; offset: number } | null = null;
  let lastScroll: ScrollSample | null = null;
  const follow = signal(true);
  let scrollingBack = false;
  const pin = (next: boolean) => {
    pinned = next;
    follow.set(next);
  };
  const followLatest = () => {
    scrollingBack = false;
    pin(true);
  };
  const prefetch = () => {
    if (settling || !scrollingBack || !lastScroll?.nearStart || lastScroll.remaining <= pinSlack) return;
    scrollingBack = false;
    void scope.history()?.load(true);
  };
  const track = () => {
    void list?.measureScrollPosition().then((position) => {
      if (!settling) reading = position;
    });
  };
  let lastThread = untracked(scope.selection);
  let lastTail = untracked(scope.itemIds).at(-1);
  let lastBubble = untracked(() => rows().findLast((row) => row.kind === "bubble")?.key);
  effect(() => {
    const thread = scope.selection();
    const tail = scope.itemIds().at(-1);
    const bubble = rows().findLast((row) => row.kind === "bubble")?.key;
    if (thread !== lastThread) {
      lastThread = thread;
      lastScroll = null;
      above.set(false);
      below.set(false);
      away.set(false);
      followLatest();
    }
    if (bubble !== lastBubble && tail !== lastTail) followLatest();
    lastBubble = bubble;
    lastTail = tail;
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
  const jump = (anchor: Anchor) => {
    scrollingBack = false;
    pin(false);
    list?.scrollToIndex({ index: anchor.index, animated: true, viewPosition: 0, viewOffset: 12 });
  };
  return (
    <View class="min-h-0 flex-1">
      <If when={scope.loadError()}>
        <View class={`pt-4 ${readingGutter}`}>
          <StatusLine testID={scopedTestId(scope, "thread-load-error")} status={errorStatus(t("thread.loadFailed"))} multiline />
        </View>
      </If>
      <List
        testID={scopedTestId(scope, "conversation")}
        ref={(node) => {
          list = node;
        }}
        each={rows()}
        keyExtractor={(row) => row.key}
        scrollbar={!menuSheetShown()}
        initialScrollAtEnd
        maintainVisibleContentPosition={follow() ? { autoscrollToBottomThreshold: pinSlack } : undefined}
        estimatedItemSize={80}
        header={
          <If when={scope.history()?.available() ? scope.history() : null}>
            {(history) => (
              <View class={`w-full self-center flex-row items-center gap-3 pb-2 ${readingGutter}`} style={{ maxWidth: columnWidth }}>
                <View class="h-px flex-1 bg-line-1" />
                <Button size="small" variant="outline" testID={scopedTestId(scope, "thread-history-load")}
                  icon={history().failed() ? "refresh" : "arrow-up"}
                  busy={history().load.busy()}
                  label={historyLabel(history())}
                  disabled={history().load.busy()}
                  onPress={() => { pin(false); void history().load(false); }} />
                <View class="h-px flex-1 bg-line-1" />
              </View>
            )}
          </If>
        }
        loadMoreAtStartThreshold={prefetchScreens}
        onLoadMoreAtStart={prefetch}
        onWheel={({ delta }) => {
          if (delta.y === 0) return;
          scrollingBack = delta.y < 0;
          if (scrollingBack && above()) pin(false);
          prefetch();
        }}
        onScrollDragStart={() => { if (above()) { scrollingBack = true; pin(false); } }}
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
          const previous = lastScroll;
          lastScroll = historySample(event.offset.y, event.size.height, event.contentSize.height, previous);
          const { remaining, nearStart } = lastScroll;
          away.set(remaining > 240);
          if (!settling) {
            const scrolledUp = previous !== null && event.offset.y < previous.y - 1 && remaining > previous.remaining + 1;
            if (remaining <= pinSlack) {
              if (previous && previous.remaining > pinSlack) scrollingBack = false;
              pin(true);
            } else if (scrolledUp || (scrollingBack && nearStart && (!previous || event.offset.y <= previous.y))) {
              pin(false);
              prefetch();
            } else if (pinned) list?.scrollToEnd({ animated: false });
          }
          above.set(event.offset.y > 1);
          below.set(remaining > 1);
          track();
        }}
        contentClass="pt-4 pb-14"
        class="flex-1"
      >
        {(row, index) => <RowView scope={scope} row={row} spaceAfter={rows()[index() + 1]?.gap ?? 0} fresh={fresh} />}
      </List>
      <EdgeFade edge="top" visible={above()} testID={scopedTestId(scope, "fade-top")} />
      <EdgeFade edge="bottom" visible={below()} testID={scopedTestId(scope, "fade-bottom")} />
      <If when={scope.role === "main" && !isNarrow()}>
        <NavRail anchors={anchors()} active={active()} onJump={jump} />
      </If>
      <If when={away()}>
        <View class="absolute inset-x-0 bottom-2 z-20 items-center" style={{ pointerEvents: "box-none" }}>
          <Pop>
          <FloatingIconButton
            icon="arrow-down"
            label={t("thread.scrollToBottom")}
            tooltip={<Tip label={t("thread.scrollToBottom")} placement="top" />}
            onPress={() => {
              followLatest();
              list?.scrollToEnd({ animated: true });
            }}
            testID={scopedTestId(scope, "scroll-bottom")}
          />
          </Pop>
        </View>
      </If>
    </View>
  );
}
