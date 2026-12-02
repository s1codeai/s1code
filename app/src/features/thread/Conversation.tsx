import { computed, effect, List, signal, untracked, View, type ListRef } from "nsh";
import { t } from "nsh/i18n";
import { currentItemIds, currentThreadId, currentTurns, item, itemForRowLayout, loadOlder } from "../../store/client";
import { EdgeFade } from "../../ui/EdgeFade";
import { FloatingIconButton } from "../../ui/IconButton";
import { columnStyle, isNarrow } from "../../ui/layout";
import { Tip } from "../../ui/Tip";
import { isExpanded, lastToggled } from "../shell/state";
import { AgentText } from "./AgentText";
import { Bubble } from "./Bubble";
import { FileList } from "./FileList";
import { PlanCard } from "./PlanCard";
import { activeAnchor, anchorsOf, NavRail, type Anchor } from "./NavRail";
import { Footer } from "./Footer";
import { buildRows, type Gap, type Row } from "./rows";
import { SubagentGroup, SubagentRow } from "./Subagents";
import { ContextRule, ExploredStep, ItemStep, ThinkingStep, WorkedStep } from "./Steps";

type RowOf<K extends Row["kind"]> = Extract<Row, { kind: K }>;

const pinSlack = 32;

function rowBody(kind: Row["kind"], row: () => Row) {
  let last = untracked(row);
  const as = <K extends Row["kind"]>() => {
    const value = row();
    if (value && value.kind === kind) last = value;
    return last as RowOf<K>;
  };
  switch (kind) {
    case "bubble":
      return <Bubble itemId={as<"bubble">().itemId} />;
    case "worked":
      return <WorkedStep rowKey={as<"worked">().key} durationMs={as<"worked">().durationMs} failures={as<"worked">().failures} arriving={as<"worked">().arriving} open={as<"worked">().open} />;
    case "delegation":
      return <SubagentRow value={item(as<"delegation">().itemId)} />;
    case "delegates":
      return <SubagentGroup rowKey={as<"delegates">().key} itemIds={as<"delegates">().itemIds} open={as<"delegates">().open} />;
    case "step":
      return <ItemStep itemId={as<"step">().itemId} nested={as<"step">().nested} />;
    case "explored":
      return <ExploredStep rowKey={as<"explored">().key} itemIds={as<"explored">().itemIds} open={as<"explored">().open} />;
    case "text":
      return <AgentText itemId={as<"text">().itemId} />;
    case "plan":
      return <PlanCard itemId={as<"plan">().itemId} />;
    case "thinking":
      return <ThinkingStep />;
    case "footer":
      return <Footer itemId={as<"footer">().itemId} endedAt={as<"footer">().endedAt} />;
    case "files":
      return <FileList files={as<"files">().files} />;
    case "rule":
      return <ContextRule itemId={as<"rule">().itemId} />;
  }
}

function RowView(props: { row: () => Row }) {
  const kind = computed<Row["kind"]>((previous) => props.row()?.kind ?? previous ?? "thinking");
  const gap = computed<Gap>((previous) => props.row()?.gap ?? previous ?? "none");
  return (
    <View
      class="w-full self-center"
      style={columnStyle()}
      classList={{
        "pt-[2px]": gap() === "step",
        "pt-4": gap() === "block",
        "pt-2": gap() === "tight",
      }}
    >
      {() => rowBody(kind(), props.row)}
    </View>
  );
}

export function Conversation() {
  let activeTurnId: string | undefined;
  const rows = computed(() => {
    const previousActive = activeTurnId;
    const turns = currentTurns();
    activeTurnId = turns.findLast((turn) => turn.endedAt == null)?.turnId;
    return buildRows({
      ids: currentItemIds(),
      item: itemForRowLayout,
      turns,
      previousActive,
      isOpen: (key) => isExpanded(currentThreadId(), key),
    });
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
  const follow = signal(true);
  const track = () => {
    void list?.measureScrollPosition().then((position) => {
      if (!settling) reading = position;
    });
  };
  let lastBubble = untracked(() => rows().findLast((row) => row.kind === "bubble")?.key);
  effect(() => {
    const bubble = rows().findLast((row) => row.kind === "bubble")?.key;
    if (bubble !== lastBubble) {
      lastBubble = bubble;
      pinned = true;
      follow.set(true);
    }
    void Promise.resolve().then(() => {
      if (pinned) list?.scrollToEnd({ animated: false });
      track();
    });
  });
  const seen = untracked(() => lastToggled()?.serial ?? 0);
  effect(() => {
    const toggle = lastToggled();
    if (!toggle || toggle.serial <= seen || toggle.threadId !== untracked(currentThreadId)) return;
    const kept = reading;
    pinned = false;
    settling = true;
    follow.set(false);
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
  return (
    <View class="min-h-0 flex-1">
      <List
        testID="conversation"
        ref={(node) => {
          list = node;
        }}
        each={rows()}
        keyExtractor={(row) => row.key}
        maintainVisibleContentPosition={follow() ? { autoscrollToBottomThreshold: pinSlack } : undefined}
        estimatedItemSize={32}
        onLoadMoreAtStart={() => void loadOlder()}
        onViewableItemsChange={({ viewableItems }) => {
          if (viewableItems.length === 0) return;
          const indexes = viewableItems.map((token) => token.index);
          visible.set({ first: Math.min(...indexes), last: Math.max(...indexes) });
          track();
        }}
        onScroll={(event) => {
          const remaining = event.contentSize.height - event.offset.y - event.size.height;
          away.set(remaining > 240);
          if (!settling) {
            pinned = remaining <= pinSlack;
            follow.set(pinned);
          }
          above.set(event.offset.y > 1);
          below.set(remaining > 1);
          track();
        }}
        contentClass="pt-2.5 pb-[26px]"
        class="flex-1"
      >
        {(row) => <RowView row={row} />}
      </List>
      <EdgeFade edge="top" visible={above()} testID="fade-top" />
      <EdgeFade edge="bottom" visible={below()} testID="fade-bottom" />
      <If when={!isNarrow()}>
        <NavRail anchors={anchors()} active={activeAnchor(anchors(), visible().first, visible().last)} onJump={jump} />
      </If>
      <If when={away()}>
        <View class="absolute inset-x-0 bottom-2 items-center" style={{ pointerEvents: "box-none" }}>
          <FloatingIconButton
            icon="arrow-down"
            iconSize={16}
            label={t("thread.scrollToBottom")}
            tooltip={<Tip label={t("thread.scrollToBottom")} placement="top" />}
            onPress={() => list?.scrollToEnd({ animated: true })}
            testID="scroll-bottom"
          />
        </View>
      </If>
    </View>
  );
}
