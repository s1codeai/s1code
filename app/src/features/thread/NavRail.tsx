import { computed, signal, View, windowSize } from "nsh";
import { t } from "nsh/i18n";
import { clamp, partitionPoint } from "../../lib/collections";
import { watch } from "../../lib/reactive";
import { item } from "../../store/selection";
import { plainContextText } from "../../store/threads";
import { corner } from "../../ui/control";
import { motionEnabled } from "../../ui/motion";
import { ScrollChain } from "../../ui/RenderFrame";
import { focusRing } from "../../ui/styles";
import { titleBarHeight } from "../../ui/TitleBar";
import { HoverCardTip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { plainMarkdown } from "./preview";
import type { ShellRow } from "./display";
import type { Speaker } from "./rows";

export type Anchor = { index: number; itemId: string; replyId: string | null };

export function anchorsOf<R extends ShellRow>(rows: R[], speakerOf: (row: R) => Speaker | undefined, previous?: Anchor[]): Anchor[] {
  const anchors: Anchor[] = [];
  rows.forEach((row, index) => {
    const speaker = speakerOf(row);
    if (!speaker || !row.itemId) return;
    const last = anchors.at(-1);
    if (speaker === "user") anchors.push({ index, itemId: row.itemId, replyId: null });
    else if (last) last.replyId = row.itemId;
  });
  if (!previous) return anchors;
  let unchanged = previous.length === anchors.length;
  for (const [index, anchor] of anchors.entries()) {
    const old = previous[index];
    if (old && old.itemId === anchor.itemId && old.index === anchor.index && old.replyId === anchor.replyId) anchors[index] = old;
    else unchanged = false;
  }
  return unchanged ? previous : anchors;
}

export function activeAnchor(anchors: Anchor[], firstVisible: number, lastVisible: number, atEnd: boolean): number {
  const shown = atEnd ? lastVisible : Math.max(firstVisible, lastVisible - 1);
  return Math.max(0, partitionPoint(anchors, anchor => anchor.index <= shown) - 1);
}

const FEWEST = 3;
const SPACING = 9;
const TIGHTEST = 5;
const TICK = 16;
const PAD = 6;
const TALLEST = 0.46;
const ROOMY = 48;
const FADE_MS = 150;

export function railMarks(count: number, room: number): { height: number; marks: number } {
  const height = Math.min(Math.max(0, count - 1) * SPACING, Math.max(0, room));
  return { height, marks: Math.min(count, Math.max(2, Math.floor(height / TIGHTEST) + 1)) };
}

export const markOf = (index: number, count: number, marks: number) => marks >= count ? index : Math.round(index / (count - 1) * (marks - 1));

export const messageAt = (y: number, height: number, count: number) =>
  height > 0 ? Math.round(clamp(y / height, 0, 1) * (count - 1)) : 0;

function excerpt(text: string, limit: number): string {
  let result = "";
  for (const line of text.split("\n", 40)) {
    const value = /^\s*(```|~~~)/.test(line) ? "" : plainMarkdown(line);
    if (value) result += result ? ` ${value}` : value;
    if (result.length > limit) return `${Array.from(result).slice(0, limit - 1).join("")}…`;
  }
  return result;
}

const reach = [1, 0.78, 0.55];

function Tick(props: { y: number; distance: number; active: boolean; shown: boolean; testID: string }) {
  const scale = () => Math.max(reach[props.distance] ?? 0.38, props.active ? 0.63 : 0);
  const strong = () => props.active || props.distance === 0;
  return (
    <View
      testID={props.testID}
      class="pointer-events-none absolute left-1 top-0 h-0.5 origin-left rounded-full"
      classList={{ "bg-fg-1": strong(), "bg-fg-2": !strong() && props.shown, "bg-fg-4": !strong() && !props.shown }}
      style={{
        width: TICK,
        transform: [{ translateY: props.y }, { scaleX: scale() }],
        transitionProperty: "transform, background-color",
        transitionDuration: motionEnabled() ? FADE_MS : 0,
        transitionTimingFunction: "cubic-bezier(0.165, 0.84, 0.44, 1)",
      }}
    />
  );
}

const moves = new Map<string, number>([["ArrowUp", -1], ["ArrowDown", 1], ["Home", -Infinity], ["End", Infinity]]);
const navKeys = [...moves.keys()];

export function NavRail(props: {
  anchors: Anchor[];
  active: number;
  visible: { first: number; last: number };
  overflowing: boolean;
  margin: number;
  onJump: (anchor: Anchor) => void;
}) {
  const chain = ScrollChain();
  const hover = signal<string | null>(null);
  const count = () => props.anchors.length;
  const shown = () => count() >= FEWEST && props.overflowing;
  const tucked = () => props.margin < ROOMY;
  const rail = computed(() => railMarks(count(), windowSize().height * TALLEST));
  const toPageCentre = () => windowSize().height / 2 - titleBarHeight();
  const pointed = computed(() => {
    const id = hover();
    return id === null ? -1 : props.anchors.findIndex((anchor) => anchor.itemId === id);
  });
  const current = () => props.anchors[pointed() < 0 ? props.active : pointed()];
  const mark = (index: number) => markOf(index, count(), rail().marks);
  const y = (at: number) => rail().marks > 1 ? PAD + at * rail().height / (rail().marks - 1) - 1 : PAD - 1;
  const ticks = computed(() => {
    const groups: { key: string; first: number; last: number }[] = [];
    props.anchors.forEach((anchor, index) => {
      const at = mark(index);
      const group = groups[at];
      if (group) group.last = index;
      else groups[at] = { key: anchor.itemId, first: index, last: index };
    });
    return groups;
  });
  const onScreen = (first: number, last: number) => {
    const start = props.anchors[first]?.index ?? 0;
    const end = props.anchors[last + 1]?.index ?? Infinity;
    return start <= props.visible.last && end > props.visible.first;
  };
  const point = (at: number) => hover.set(props.anchors[at]?.itemId ?? null);
  const nearest = (at: number) => messageAt(at - PAD, rail().height, count());
  const ask = (anchor: Anchor | undefined) => plainContextText(item(anchor?.itemId ?? "")?.text ?? "");
  const answer = (anchor: Anchor) => anchor.replyId ? excerpt(item(anchor.replyId)?.text ?? "", 240) : "";
  watch(shown, (visible) => { if (!visible) hover.set(null); });
  return (
    <If when={count() >= FEWEST}>
      <View
        testID="nav-rail"
        class="absolute left-0 top-0 z-20 justify-center"
        classList={{ "opacity-0": !shown() || (tucked() && pointed() < 0) }}
        style={{ height: 2 * toPageCentre(), pointerEvents: shown() ? "box-none" : "none", transitionProperty: "opacity", transitionDuration: motionEnabled() ? FADE_MS : 0 }}
        accessibilityElementsHidden={!shown()}
      >
        <View
          testID="nav-strip"
          role="button"
          focusable={shown()}
          captureKeys={navKeys}
          accessibilityLabel={t("thread.jumpTo", { text: excerpt(ask(current()), 60) })}
          class={`relative ${corner.glyph} ${focusRing}`}
          style={{ height: rail().height + 2 * PAD, width: tucked() ? TICK - 2 : TICK + 12, marginLeft: tucked() ? 0 : 8 }}
          onMouseMove={({ position, pressedButton }) => { if (pressedButton === null) point(nearest(position.y)); }}
          onMouseLeave={() => hover.set(null)}
          onWheel={({ delta }) => chain?.(delta.y)}
          onFocusOut={() => hover.set(null)}
          onKeyDown={({ key, modifiers }) => {
            const by = moves.get(key);
            if (by === undefined || modifiers.platform || modifiers.control || modifiers.alt) return;
            point(clamp((pointed() < 0 ? props.active : pointed()) + by, 0, count() - 1));
          }}
          onPress={({ clickCount, position }) => {
            const anchor = clickCount === 0 ? current() : props.anchors[nearest(position.y)];
            hover.set(null);
            if (anchor) props.onJump(anchor);
          }}
        >
          <Each of={ticks()} key={(tick) => tick.key}>
            {(tick, at) => (
              <Tick
                testID={`nav-mark-${tick().key}`}
                y={y(at())}
                distance={pointed() < 0 ? reach.length : Math.abs(at() - mark(pointed()))}
                active={props.active >= tick().first && props.active <= tick().last}
                shown={onScreen(tick().first, tick().last)}
              />
            )}
          </Each>
          <Each of={props.anchors.filter((_, index) => index === pointed())} key={(anchor) => anchor.itemId}>
            {(anchor) => (
              <View class="pointer-events-none absolute left-0 h-3 w-6" style={{ top: y(mark(pointed())) - PAD + 1 }} tooltip={
                <HoverCardTip compact open testID="nav-preview" size="large" onOpenChange={() => undefined} content={() => (
                  <View class="gap-0.5">
                    <Txt size="small" weight="medium" lines={1}>{excerpt(ask(anchor()), 120)}</Txt>
                    <If when={answer(anchor())}>{(text) => <Txt size="small" tone="2" lines={3}>{text()}</Txt>}</If>
                  </View>
                )} />
              } />
            )}
          </Each>
        </View>
      </View>
    </If>
  );
}
