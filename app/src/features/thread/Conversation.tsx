import { cleanup, computed, List, signal, untracked, View, type ListRef, type ScrollEvent } from "nsh";
import { t } from "nsh/i18n";
import { moving, Pop } from "../../ui/motion";
import { EdgeFade } from "./EdgeFade";
import { FloatingIconButton } from "../../ui/IconButton";
import { columnWidth, isNarrow, readingGutter } from "../../ui/layout";
import { menuSheetShown } from "../../ui/Menu";
import { Tip } from "../../ui/Tip";
import { errorStatus, StatusLine } from "../../ui/Status";
import { rememberRecent } from "../../lib/collections";
import { latest, watch } from "../../lib/reactive";
import { threadKey } from "../../store/session";
import { distanceToEnd, endSlack, estimatedRow, followsEnd, jumpToEnd, jumpToMessage } from "./reading";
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

type Reading = { key: string; index: number; offset: number };
const positions = new Map<string, Reading>();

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

function RowView(props: { scope: ThreadScope; row: () => Row; fresh: (key: string) => boolean }) {
  const kind = computed<Row["kind"]>((previous) => props.row()?.kind ?? previous ?? "working");
  const gap = computed<Gap>((previous) => props.row()?.gap ?? previous ?? 0);
  return (
    <View
      class={`w-full self-center ${readingGutter}`}
      style={{ maxWidth: columnWidth, paddingTop: gap() }}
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
  let sent = { thread: untracked(scope.threadId), loaded: untracked(rows).length > 0, keys: new Set(bubbleKeys()) };
  watch(() => [scope.threadId(), rows()] as const, ([thread, list]) => {
    if (thread !== sent.thread || !sent.loaded) sent = { thread, loaded: list.length > 0, keys: new Set(bubbleKeys()) };
  });
  const fresh = (key: string) => {
    if (untracked(scope.threadId) !== sent.thread || !sent.loaded || sent.keys.has(key)) return false;
    sent.keys.add(key);
    return key === bubbleKeys().at(-1);
  };
  const visible = signal<{ first: number; last: number }>({ first: 0, last: 0 });
  const active = computed(() => activeAnchor(anchors(), visible().first, visible().last));
  const away = signal(false);
  const above = signal(false);
  const below = signal(false);
  let list: ListRef | null = null;
  let viewport = 0;
  let lastScroll: ScrollEvent | undefined;
  let reading: (Reading & { event?: ScrollEvent }) | undefined;
  let restore: Reading | undefined;
  let settling = false;
  const measure = latest();
  const move = latest();
  const follow = signal(true);
  let current: string | undefined;
  const pin = (next: boolean) => {
    if (untracked(follow) === next) return;
    follow.set(next);
    if (next && current) positions.delete(current);
  };
  const track = () => {
    if (settling || !list) return;
    const fresh = measure();
    const items = untracked(rows);
    const event = lastScroll;
    void list.measureScrollPosition().then((position) => {
      if (!fresh() || !position) return;
      const row = items[position.index];
      if (!row) return;
      const previous = reading?.event;
      const exact = event && previous && reading?.key === row.key && previous.contentSize.height === event.contentSize.height
        ? reading.offset + event.offset.y - previous.offset.y : position.offset;
      const offset = Math.abs(exact - position.offset) <= 2 ? exact : position.offset;
      reading = { index: position.index, offset, key: row.key, event };
      if (current && !untracked(follow)) rememberRecent(positions, current, reading, 50);
    });
  };
  const place = (index: number, offset: number) => list?.scrollToIndex({ index, viewOffset: -offset, animated: false });
  let lastSent = untracked(scope.lastSentId);
  let lastCount = 0;
  let lastKey: string | undefined;
  const identity = () => {
    const envId = scope.envId();
    const threadId = scope.threadId();
    return envId && threadId ? `${scope.role}/${threadKey({ envId, threadId })}` : undefined;
  };
  watch(() => [identity(), rows(), scope.lastSentId()] as const, ([id, items, sentId]) => {
    const changed = current !== id;
    if (changed) {
      current = id;
      move();
      measure();
      settling = false;
      restore = id ? positions.get(id) : undefined;
      reading = restore;
      lastScroll = undefined;
      above.set(false);
      below.set(false);
      away.set(false);
      pin(!restore);
    }
    const sentHere = sentId !== lastSent;
    lastSent = sentId;
    if (sentHere) {
      restore = undefined;
      pin(true);
    }
    const tail = items.at(-1)?.key;
    const changedRows = items.length !== lastCount || tail !== lastKey;
    lastCount = items.length;
    lastKey = tail;
    if (!items.length || (!changed && !changedRows && !sentHere)) return;
    const saved = restore;
    restore = undefined;
    const index = saved ? items.findIndex((item) => item.key === saved.key) : -1;
    if (saved && index < 0) pin(true);
    if (settling || (!saved && !follow())) return;
    const fresh = move();
    void Promise.resolve().then(() => {
      if (!fresh()) return;
      if (saved && index >= 0) place(index, saved.offset);
      else if (follow()) list?.scrollToEnd({ animated: false });
      track();
    });
  });
  const seen = untracked(() => lastToggled()?.serial ?? 0);
  watch(lastToggled, (toggle) => {
    if (!list || !toggle || toggle.serial <= seen || toggle.threadId !== scope.threadId()) return;
    const kept = reading;
    const fresh = move();
    measure();
    settling = true;
    pin(false);
    void list.measureScrollPosition().then((after) => {
      if (!fresh()) return;
      if (kept && after && (kept.index !== after.index || Math.abs(after.offset - kept.offset) > endSlack)) {
        place(kept.index, kept.offset);
      }
      settling = false;
      track();
    });
  });
  const jump = (anchor: Anchor) => {
    if (!list) return;
    move();
    settling = false;
    pin(false);
    jumpToMessage(list, anchor.index, visible(), viewport, moving(), reading);
  };
  cleanup(() => { move(); measure(); });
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
        smoothWheel
        initialScrollAtEnd
        onLayout={({ bounds }) => { viewport = bounds.size.height; }}
        maintainVisibleContentPosition={follow() ? { autoscrollToBottomThreshold: endSlack } : undefined}
        estimatedItemSize={estimatedRow}
        onLoadMoreAtStart={() => void scope.loadOlder()}
        onViewableItemsChange={({ viewableItems }) => {
          if (viewableItems.length === 0) return;
          const indexes = viewableItems.map((token) => token.index);
          const first = Math.min(...indexes);
          const last = Math.max(...indexes);
          visible.set({ first, last });
          if (first > 0) above.set(true);
          if (last < rows().length - 1) below.set(true);
          if (!lastScroll) track();
        }}
        onScroll={(event) => {
          const remaining = distanceToEnd(event);
          const previous = lastScroll;
          lastScroll = event;
          away.set(remaining > 240);
          if (!settling) pin(followsEnd(previous, event, untracked(follow)));
          above.set(event.offset.y > 1);
          below.set(remaining > 1);
          track();
        }}
        contentClass="pt-4 pb-14"
        class="flex-1"
      >
        {(row) => <RowView scope={scope} row={row} fresh={fresh} />}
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
              if (!list) return;
              move();
              settling = false;
              pin(true);
              jumpToEnd(list, lastScroll, moving());
            }}
            testID={scopedTestId(scope, "scroll-bottom")}
          />
          </Pop>
        </View>
      </If>
    </View>
  );
}
