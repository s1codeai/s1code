import { cleanup, computed, List, signal, untracked, View, type ListRef, type ScrollEvent, type JSX, type Size, type ViewRef, type ViewStyle } from "nsh";
import { t } from "nsh/i18n";
import { moving } from "../../ui/motion";
import { scrollbarTheme } from "../../ui/scrollbar";
import { ResultLocator, ResultSource, type ResultPosition } from "../../ui/Result";
import { resultNavigation } from "./resultNavigation";
import { resultExcerpt } from "./quote";
import { EdgeFade } from "./EdgeFade";
import { Button } from "../../ui/Button";
import { IconButton } from "../../ui/IconButton";
import { PanelNote } from "../../ui/PanelBar";
import { pending } from "../../lib/timers";
import { chatColumn } from "../../ui/appearance";
import { isNarrow, readingGutter, readingMargin } from "../../ui/layout";
import { menuSheetShown } from "../../ui/Menu";
import { errorStatus, StatusLine } from "../../ui/Status";
import { titleBarHeight } from "../../ui/TitleBar";
import { rememberRecent } from "../../lib/collections";
import { latest, watch } from "../../lib/reactive";
import { failureText } from "../../shared/failures";
import { isInterrupted, rootOf, threadKey } from "../../store/session";
import { distanceToEnd, endSlack, estimatedRow, openingRowSize, followsEnd, jumpToEnd, jumpToMessage, readingOffset, returnTo, shiftWithinRow } from "./reading";
import { expandedKeys, lastToggled } from "./expanded";
import { glance } from "./glance";
import { ChatSkeleton } from "./ChatSkeleton";
import { ScrollChain } from "../../ui/RenderFrame";
import { activeAnchor, anchorsOf, NavRail, type Anchor } from "./NavRail";
import type { Display, RowPlace, ShellRow } from "./display";
import type { Gap } from "./rows";
import { scopedTestId, ThreadScopeContext, type ThreadScope } from "./scope";

type RowViews = Map<string, () => ViewRef | undefined>;
type Reading = { key: string; index: number; offset: number; event?: ScrollEvent; height?: number };
const positions = new Map<string, Reading>();

const prefetchScreens = 1.25;
const SEEK_ROOM = 0.2;
const SEEK_FLOOR = 40;

type ScrollSample = { event: ScrollEvent; at: number; nearStart: boolean };

function historySample(event: ScrollEvent, previous?: ScrollSample): ScrollSample {
  const at = Date.now();
  const height = event.size.height;
  const extent = Math.max(0, event.contentSize.height - height);
  const elapsed = previous ? at - previous.at : 0;
  const speed = previous && elapsed >= 8 && elapsed < 400 ? Math.max(0, (previous.event.offset.y - event.offset.y) * 1000 / elapsed) : 0;
  const lead = Math.max(700, height * prefetchScreens) + speed * 0.6;
  const distance = Math.min(lead, Math.max(2400, height * 3), extent * 0.65);
  return { event, at, nearStart: event.offset.y <= distance };
}

function historyLabel(history: NonNullable<ReturnType<ThreadScope["history"]>>) {
  if (history.load.busy()) return t("thread.loadingEarlier");
  return history.failed() ? t("thread.retryEarlier") : t("thread.loadEarlier");
}

function RowView(props: {
  display: Display;
  scope: ThreadScope;
  row: () => ShellRow;
  views: RowViews;
  next?: ShellRow;
  fresh: (key: string) => boolean;
  arrived: (key: string) => boolean;
  navigation: ReturnType<typeof resultNavigation>;
  bound: boolean;
  visible: boolean;
}) {
  let rowView: ViewRef | undefined;
  const ref = () => rowView;
  watch(() => props.row()?.key, (key) => {
    if (!key) return;
    const views = props.views;
    views.set(key, ref);
    return () => { if (views.get(key) === ref) views.delete(key); };
  });
  const source = () => props.row()?.itemId ?? "";
  const kind = computed<string>((previous: string | undefined) => props.row()?.kind ?? previous ?? "");
  const place: RowPlace = { scope: props.scope, fresh: (key) => props.fresh(key), arrived: (key) => props.arrived(key), bound: () => props.bound };
  const locator = computed((): ResultPosition | undefined => {
    const target = props.navigation.current();
    if (!target || target.itemId !== source() || !props.visible) return undefined;
    return async (format, text, view) => {
      if (!rowView || target.format !== format) return false;
      if (format !== "output" && format !== "html" && resultExcerpt(text(), format) !== target.excerpt) return false;
      return props.navigation.align(target, rowView, view);
    };
  });
  const inset = () => props.row()?.inset === true;
  const spaceAfter = (inside: boolean): Gap => ((inset() && props.next?.inset === true) === inside ? props.next?.gap ?? 0 : 0);
  return (
    <View
      ref={view => { rowView = view; }}
      class={`w-full self-center ${readingGutter}`}
      style={{ maxWidth: chatColumn(), paddingBottom: spaceAfter(false) }}
    >
      <ResultSource.Provider value={source}>
        <ResultLocator.Provider value={locator}>
          <View classList={{ "ml-3.5 border-l border-line-2 pl-3": inset() }} style={{ paddingBottom: spaceAfter(true) }}>
            {() => props.display.draw(kind(), props.row, place)}
          </View>
        </ResultLocator.Provider>
      </ResultSource.Provider>
    </View>
  );
}

export function Conversation(props: { display: Display; inset?: number; topInset?: number; shift?: ViewStyle; head?: JSX.Element }) {
  const scope = ThreadScopeContext();
  const root = computed(() => rootOf(scope.thread()));
  const hasSetup = computed(() => Boolean(scope.thread()?.worktreeSetup));
  const display = computed(() => props.display);
  const project = computed(() => display().projector());
  const expanded = computed(() => expandedKeys(scope.threadId()));
  const timeline = computed(() => {
    const open = expanded();
    return project()({
      ...scope.rowItems(),
      turns: scope.turns(),
      root: root(),
      setup: hasSetup(),
      isToggled: (key) => open?.has(key) ?? false,
    });
  });
  const rows = computed(() => {
    const history = timeline();
    const pending = scope.queued();
    return pending.length ? history.concat(display().queued(pending, history.length > 0)) : history;
  });
  const byUser = (row: ShellRow) => display().speaker(row) === "user";
  const anchors = computed<Anchor[]>((previous: Anchor[] | undefined) => anchorsOf(timeline(), (row) => display().speaker(row), previous));
  const opened = () => ({ thread: untracked(scope.selection), loaded: untracked(rows).length > 0, keys: new Set(untracked(rows).map((row) => row.key)) });
  let drawn = opened();
  watch(() => [scope.selection(), rows()] as const, ([thread]) => {
    if (thread !== drawn.thread || !drawn.loaded) drawn = opened();
  });
  const arrived = (key: string) => {
    if (untracked(scope.selection) !== drawn.thread || !drawn.loaded || drawn.keys.has(key)) return false;
    drawn.keys.add(key);
    return true;
  };
  const fresh = (key: string) => {
    if (!arrived(key)) return false;
    const last = untracked(rows).findLast(byUser);
    return last?.key === key && last.itemId === untracked(scope.itemIds).at(-1);
  };
  const visible = signal<{ first: number; last: number }>({ first: 0, last: 0 });
  const away = signal(false);
  const above = signal(false);
  const below = signal(false);
  const atMessageStart = signal(false);
  const picked = signal<{ itemId: string; reached: boolean } | null>(null);
  const active = computed(() => {
    const target = picked();
    const index = target ? anchors().findIndex((anchor) => anchor.itemId === target.itemId) : -1;
    return index < 0 ? activeAnchor(anchors(), visible().first, visible().last, !below()) : index;
  });
  watch(visible, ({ first, last }) => {
    const target = untracked(picked);
    if (!target) return;
    const index = untracked(anchors).find((anchor) => anchor.itemId === target.itemId)?.index ?? -1;
    if (index >= first && index <= last) target.reached = true;
    else if (target.reached) picked.set(null);
  });
  const views: RowViews = new Map();
  let list: ListRef | null = null;
  const pane = signal<Size>({ width: 0, height: 0 }, { equals: (a, b) => a.width === b.width && a.height === b.height });
  let lastScroll: ScrollSample | undefined;
  let reading: Reading | undefined;
  let restore: Reading | undefined;
  let settling = false;
  const measure = latest();
  const move = latest();
  const follow = signal(true);
  let current: string | undefined;
  let scrollingBack = false;
  let byHand = false;
  const rowSize = signal(estimatedRow);
  const spokenText = (row: ShellRow) => (row.itemId && display().speaker(row) === "agent" ? scope.item(row.itemId)?.text : undefined);
  const openingSize = () => untracked(() => openingRowSize(rows(), spokenText));
  const pin = (next: boolean) => {
    if (untracked(follow) === next) return;
    follow.set(next);
    if (next) rowSize.set(openingSize());
    if (next && current) positions.delete(current);
  };
  const followLatest = () => {
    scrollingBack = false;
    picked.set(null);
    pin(true);
  };
  const fill = pending();
  const fillWindow = () => {
    const history = scope.history();
    if (!history?.canPrefetch() || !follow() || visible().first > 0 || visible().last + 1 < rows().length) return;
    fill.frame(() => {
      if (!list || settling || !follow() || history !== scope.history()) return;
      const items = rows();
      const first = items[0], last = items.at(-1);
      if (!first || !last || visible().first > 0 || visible().last + 1 < items.length) return;
      const top = views.get(first.key)?.();
      const bottom = views.get(last.key)?.();
      if (!top || !bottom) return;
      void Promise.all([list.measure(), top.measure(), bottom.measure()]).then(([area, start, end]) => {
        if (!area || !start || !end || !follow() || settling || history !== scope.history() || items !== rows()) return;
        const height = area.bounds.size.height;
        if (height > 0 && start.pagePosition.y >= area.pagePosition.y - endSlack
          && end.pagePosition.y + end.bounds.size.height <= area.pagePosition.y + height + endSlack) {
          void history.load(true);
        }
      });
    });
  };
  watch(() => [rows(), scope.history()?.load.busy(), visible()] as const, fillWindow);
  const prefetch = () => {
    if (settling || !scrollingBack || (!lastScroll?.nearStart && (lastScroll || untracked(visible).first > 0))) return;
    scrollingBack = false;
    const history = scope.history();
    if (history?.canPrefetch()) void history.load(true);
  };
  const remember = (row: ShellRow, next: Reading) => {
    reading = next;
    atMessageStart.set(byUser(row) && Math.abs(next.offset) <= endSlack);
    if (current && !untracked(follow)) rememberRecent(positions, current, next, 50);
  };
  const rest = pending();
  const track = (scrolling = false) => {
    if (settling || restore || !list) return;
    const items = untracked(rows);
    const event = lastScroll?.event;
    const index = untracked(visible).first;
    const top = items[index];
    const first = top?.key;
    if (scrolling && byHand && top && event && reading?.key === first && reading?.index === index && !untracked(follow)) {
      const offset = shiftWithinRow(reading, event);
      if (offset !== undefined) {
        measure();
        remember(top, { ...reading, offset, event });
        rest.after(120, () => track());
        return;
      }
    }
    const needsAnchor = !reading?.height || !reading.event || reading.key !== first || distanceToEnd(reading.event) <= endSlack
      || reading.event.contentSize.height !== event?.contentSize.height || reading.event.size.width !== event?.size.width;
    const fresh = measure();
    const view = needsAnchor && !untracked(follow) && first ? views.get(first)?.() : undefined;
    void Promise.all([list.measureScrollPosition(), view && list.measure(), view && view.measure()]).then(([position, pane, cell]) => {
      if (!fresh() || !position) return;
      const row = items[position.index];
      if (!row) return;
      const shown = row.key === first && pane && cell ? pane.pagePosition.y - cell.pagePosition.y : undefined;
      const offset = readingOffset(position.offset, reading?.key === row.key ? reading : undefined, event, shown);
      const kept = reading?.key === row.key ? reading.height : undefined;
      const height = row.key === first && cell ? cell.bounds.size.height : kept;
      if (row.key !== first) rest.after(120, () => track());
      remember(row, { index: position.index, offset, key: row.key, event, height });
    });
  };
  const place = (index: number, offset: number) => list?.scrollToIndex({ index, viewOffset: -offset, animated: false });
  let lastSent = untracked(scope.localSends);
  let lastCount = 0;
  let lastKey: string | undefined;
  watch(() => [scope.selection(), rows(), scope.localSends(), scope.history()?.load.busy()] as const, ([selection, items, sends]) => {
    const id = selection ? `${scope.role}/${threadKey(selection)}` : undefined;
    const changed = current !== id;
    if (changed) {
      current = id;
      move();
      measure();
      settling = false;
      restore = id ? positions.get(id) : undefined;
      reading = restore;
      lastScroll = undefined;
      scrollingBack = false;
      byHand = false;
      const place = restore?.event;
      above.set(!!place && place.offset.y > 1);
      below.set(!!place && distanceToEnd(place) > 1);
      atMessageStart.set(false);
      away.set(!!place && distanceToEnd(place) > 240);
      picked.set(null);
      pin(!restore);
    }
    if (changed || !lastCount) rowSize.set(openingSize());
    const sentHere = sends !== lastSent;
    lastSent = sends;
    if (sentHere) {
      restore = undefined;
      followLatest();
    }
    const tail = items.at(-1)?.key;
    const changedRows = items.length !== lastCount || tail !== lastKey;
    lastCount = items.length;
    lastKey = tail;
    const anchor = reading?.key;
    if (!changed && changedRows && !restore && anchor && !untracked(follow) && !items.some((item) => item.key === anchor)) {
      reading = undefined;
      followLatest();
    }
    if (!items.length || (!changed && !changedRows && !sentHere && !restore)) return;
    const saved = restore;
    const index = saved ? items.findIndex((item) => item.key === saved.key) : -1;
    const history = scope.history();
    if (saved && index < 0 && history?.available() && !history.failed()) {
      if (!history.load.busy()) void history.load(false);
      return;
    }
    if (saved && index < 0) {
      reading = undefined;
      followLatest();
    }
    restore = undefined;
    if (settling || (!saved && !follow())) return;
    const back = saved && index >= 0 ? returnTo(index, saved, items.length, untracked(pane).height) : undefined;
    if (back?.rowSize) rowSize.set(back.rowSize);
    if (!changed && follow()) scope.shifts.update((count) => count + 1);
    const fresh = move();
    void Promise.resolve().then(() => {
      if (!fresh()) return;
      if (back) list?.scrollToIndex({ index: back.index, viewOffset: back.viewOffset, animated: false });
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
  const beginJump = () => {
    move();
    measure();
    restore = undefined;
    settling = false;
    scrollingBack = false;
    picked.set(null);
    pin(false);
  };
  const unfold = (itemId: string, open: (key: string) => void) => display().unfold(rows, itemId, open, scope.layout(itemId));
  const navigation = resultNavigation(scope, rows, unfold, () => list, beginJump, () => (props.topInset ?? 0) + Math.max(24, pane().height * SEEK_ROOM));
  watch(() => scope.seek() !== undefined && rows().length > 0 ? scope.seek() : undefined, (itemId) => {
    if (itemId === undefined) return;
    scope.seek.set(undefined);
    const reached = () => glance(itemId);
    const key = untracked(rows).find((row) => row.itemId === itemId)?.key;
    void Promise.all([list?.measure(), key === undefined ? undefined : views.get(key)?.()?.measure()]).then(([area, row]) => {
      const top = area && row ? row.pagePosition.y - area.pagePosition.y : -1;
      const whole = !!area && !!row && top >= (props.topInset ?? 0) && top + row.bounds.size.height <= area.bounds.size.height - SEEK_FLOOR;
      if (whole) reached();
      else navigation.go({ itemId, reached });
    });
  });
  const moved = () => scope.moves.update((count) => count + 1);
  const jump = (anchor: Anchor) => {
    if (!list) return;
    navigation.cancel();
    restore = undefined;
    beginJump();
    picked.set({ itemId: anchor.itemId, reached: false });
    jumpToMessage(list, anchor.index, visible(), pane().height, moving(), reading, props.topInset);
    glance(anchor.itemId);
  };
  let chained: { offset: number; at: number } | undefined;
  const chainWheel = (delta: number) => {
    const event = lastScroll?.event;
    if (!list || !event) return;
    navigation.cancel();
    restore = undefined;
    picked.set(null);
    byHand = true;
    scrollingBack = delta < 0;
    if (scrollingBack) pin(false);
    const now = Date.now();
    const from = chained && now - chained.at < 120 ? chained.offset : event.offset.y;
    const offset = Math.max(0, Math.min(event.contentSize.height - event.size.height, from + delta));
    chained = { offset, at: now };
    list.scrollToOffset({ offset, animated: false });
    prefetch();
  };
  const toLatest = () => {
    if (!list) return;
    move();
    settling = false;
    restore = undefined;
    followLatest();
    jumpToEnd(list, lastScroll?.event, moving());
  };
  watch(away, (shown) => {
    if (!shown) return;
    scope.toLatest.set(toLatest);
    return () => scope.toLatest.set(undefined);
  });
  cleanup(() => { move(); measure(); });
  const inset = () => props.inset ?? 0;
  const unreachable = () => isInterrupted(scope.envId() ?? "");
  return (
    <ScrollChain.Provider value={chainWheel}>
      <View class="min-h-0 flex-1">
        <If when={scope.loadError()}>
          <View style={{ paddingRight: inset(), paddingTop: props.topInset }}>
            <View class={`w-full items-start gap-2 self-center pt-4 ${readingGutter}`} style={{ maxWidth: chatColumn() }}>
              <StatusLine testID={scopedTestId(scope, "thread-load-error")} status={errorStatus(t("thread.loadFailed"))} multiline />
              <Button variant="outline" size="small" label={t("files.retry")} testID={scopedTestId(scope, "thread-load-retry")} onPress={scope.retry} />
            </View>
          </View>
        </If>
        <If when={scope.loading()}>
          <View class="absolute inset-0 items-center pt-4" style={{ paddingRight: inset(), marginTop: props.topInset }}>
            <If when={!unreachable()} else={<PanelNote centered text={failureText("disconnected")} testID={scopedTestId(scope, "thread-offline")} />}>
              <View class={`min-h-0 w-full flex-1 ${readingGutter}`} style={{ maxWidth: chatColumn() }}>
                <ChatSkeleton class="h-full" testID={scopedTestId(scope, "thread-loading")} />
              </View>
            </If>
          </View>
        </If>
        <List
          testID={scopedTestId(scope, "conversation")}
          ref={(node) => {
            list = node;
            scope.viewport.set(node);
          }}
          each={rows()}
          keyExtractor={(row) => row.key}
          scrollbar={menuSheetShown() ? false : scrollbarTheme}
          smoothWheel
          initialScrollAtEnd
          onLayout={({ bounds }) => { pane.set(bounds.size); fillWindow(); moved(); }}
          maintainVisibleContentPosition={follow() ? { autoscrollToBottomThreshold: endSlack } : undefined}
          estimatedItemSize={rowSize()}
          header={
            <View class="w-full">
              {props.head}
              <If when={scope.history()?.available() ? scope.history() : null}>
                {(history) => (
                  <View class="w-full items-center pb-2">
                    <IconButton testID={scopedTestId(scope, "thread-history-load")}
                      icon={history().failed() ? "refresh" : "history"}
                      busy={history().load.busy()}
                      label={historyLabel(history())}
                      disabled={history().load.busy()}
                      onPress={() => { scrollingBack = false; pin(false); void history().load(false); }} />
                  </View>
                )}
              </If>
            </View>
          }
          loadMoreAtStartThreshold={prefetchScreens}
          onLoadMoreAtStart={prefetch}
          onWheel={({ delta }) => {
            if (delta.y === 0) return;
            navigation.cancel();
            restore = undefined;
            picked.set(null);
            byHand = true;
            scrollingBack = delta.y < 0;
            if (scrollingBack && above()) pin(false);
            prefetch();
          }}
          onScrollDragStart={() => { byHand = true; restore = undefined; picked.set(null); if (above()) { scrollingBack = true; pin(false); } }}
          onViewableItemsChange={({ viewableItems }) => {
            if (viewableItems.length === 0) return;
            let first = Infinity;
            let last = 0;
            for (const token of viewableItems) {
              first = Math.min(first, token.index);
              last = Math.max(last, token.index);
            }
            const previous = untracked(visible);
            if (first !== previous.first || last !== previous.last) visible.set({ first, last });
            moved();
            const event = lastScroll?.event;
            if (first > 0) above.set(true);
            else if (!event || event.offset.y <= endSlack) above.set(false);
            if (last < rows().length - 1) below.set(true);
            else if (!event || distanceToEnd(event) <= endSlack) below.set(false);
            if (!lastScroll) track();
          }}
          onScroll={(event) => {
            const previous = lastScroll;
            lastScroll = historySample(event, previous);
            const remaining = distanceToEnd(event);
            away.set(remaining > 240);
            if (!settling && !restore) {
              const next = followsEnd(previous?.event, event, untracked(follow));
              pin(next);
              if (next && remaining <= endSlack) scrollingBack = false;
              if (!previous || event.offset.y <= previous.event.offset.y) prefetch();
            }
            above.set(event.offset.y > 1);
            below.set(remaining > 1);
            moved();
            track(true);
          }}
          onScrollEnd={() => track()}
          contentStyle={{ paddingTop: 16 + (props.topInset ?? 0), paddingBottom: 56, paddingRight: inset() }}
          class="flex-1"
          style={props.shift}
        >
          {(row, index) => (
            <RowView display={display()} scope={scope} views={views} row={row} next={rows()[index() + 1]} fresh={fresh} arrived={arrived}
              navigation={navigation} bound={index() < rows().length} visible={index() >= visible().first && index() <= visible().last} />
          )}
        </List>
        <EdgeFade edge="top" tall={!!props.topInset} visible={above() && (!!props.topInset || !atMessageStart())} testID={scopedTestId(scope, "fade-top")} />
        <EdgeFade edge="bottom" visible={below()} testID={scopedTestId(scope, "fade-bottom")} />
        <If when={scope.role === "main" && !isNarrow()}>
          <NavRail top={props.topInset === undefined ? titleBarHeight() : 0} anchors={anchors()} active={active()} visible={visible()} overflowing={above() || below()}
            margin={readingMargin(pane().width - inset())} onJump={jump} />
        </If>
      </View>
    </ScrollChain.Provider>
  );
}
