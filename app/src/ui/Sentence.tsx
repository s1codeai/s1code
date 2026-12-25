import { computed, context, Image, pixelRatio, signal, Text, token, untracked, View, windowSize, type ViewRef } from "nsh";
import { clamp } from "../lib/collections";
import { watch } from "../lib/reactive";
import { pending } from "../lib/timers";
import { AgentMark } from "./AgentLogo";
import { baselineDrop, baselineLift, type LaidLine } from "./baseline";
import { corner } from "./control";
import { icons, type IconName } from "./icons";
import { glide, loopedValue, motionEnabled, Spinner } from "./motion";
import { focusRing } from "./styles";
import { Txt } from "./Txt";

export type SentenceMark = { agent: string } | { icon: IconName } | { busy: true };

export type SentenceCaption = { key: string; text: string; failed?: boolean; busy?: boolean };

export type SentenceUnit = {
  key: string;
  text: string;
  lead?: string;
  tail?: string;
  ink?: boolean;
  mark?: SentenceMark;
  token?: string;
  usable?: number;
  coming?: boolean;
  caption?: SentenceCaption;
  blank?: boolean;
};

export type SentenceLine = { key: string; units: SentenceUnit[] };

type Phase = "wait" | "writing" | "written";
type Slot = { at: number; cost: number; done: boolean };
type Planned = { key: string; cost: number; lead: number };

const PAST = -1e7;
const SOFT = "cubic-bezier(0.22, 1, 0.36, 1)" as const;

export type Pen = {
  plan: (units: Planned[], instant: boolean) => void;
  phase: (key: string) => Phase;
  cost: (key: string) => number;
  writing: () => boolean;
  finish: () => void;
  hold: (ms: number) => void;
};

export function createPen(): Pen {
  const slots = new Map<string, Slot>();
  const now = signal(performance.now());
  const revision = signal(0);
  const timer = pending();
  let end = 0;
  let holdUntil = 0;
  const tick = () => {
    const time = performance.now();
    now.set(time);
    let next = Infinity;
    for (const slot of slots.values()) {
      for (const at of [slot.at, slot.at + slot.cost]) if (at > time && at < next) next = at;
    }
    if (next < Infinity) timer.after(Math.max(8, next - time + 2), tick);
    else timer.cancel();
  };
  return {
    hold(ms) {
      holdUntil = performance.now() + ms;
    },
    plan(units, instant) {
      const time = performance.now();
      const floor = Math.max(time, holdUntil);
      const keys = new Set<string>();
      let previous = 0;
      for (const unit of units) {
        keys.add(unit.key);
        const known = slots.get(unit.key);
        const done = known ? known.done || known.at + known.cost <= time : instant;
        let at = known?.at ?? (instant ? PAST : Math.max(floor + 24, previous) + unit.lead);
        if (known && known.at > time) at = Math.max(known.at, previous + unit.lead);
        slots.set(unit.key, { at, cost: unit.cost, done });
        previous = done ? Math.min(previous, time) : at + unit.cost;
      }
      for (const key of slots.keys()) if (!keys.has(key)) slots.delete(key);
      end = previous;
      revision.update((count) => count + 1);
      tick();
    },
    phase(key) {
      revision();
      const time = now();
      const slot = slots.get(key);
      if (!slot || time < slot.at) return "wait";
      return slot.done || time >= slot.at + slot.cost ? "written" : "writing";
    },
    cost(key) {
      revision();
      return slots.get(key)?.cost ?? 0;
    },
    writing() {
      revision();
      return now() < end;
    },
    finish() {
      for (const slot of slots.values()) {
        slot.at = PAST;
        slot.done = true;
      }
      end = 0;
      revision.update((count) => count + 1);
      tick();
    },
  };
}

const wide = (text: string) => [...text].reduce((sum, char) => sum + (char > "\u2e7f" ? 1 : 0.55), 0);

function unitCost(unit: SentenceUnit, spaced: boolean): number {
  if (unit.blank) return 150;
  if (unit.token || unit.mark) return clamp(Math.round((wide(unit.text) + (unit.mark ? 1 : 0)) * 26 + 40), 120, 300);
  return spaced ? 34 + 11 * unit.text.length : 40 * [...unit.text].length;
}

export const sentenceSize = () => Math.round(clamp(windowSize().width * 0.039, 27, 42));

type Metrics = { font: number; line: number; spaced: boolean };
const Measure = context<() => Metrics>(() => ({ font: 42, line: 55, spaced: true }));

function Glyphs(props: { text: string; quiet?: boolean; halved?: boolean }) {
  const metrics = Measure();
  const drop = signal(0);
  const settle = (event: { lines: LaidLine[] }) => {
    const line = event.lines[0];
    if (line) drop.set(baselineDrop(line, metrics()));
  };
  return (
    <Text
      onTextLayout={settle}
      class="shrink-0 whitespace-nowrap font-semibold"
      classList={{ "text-fg-4": props.quiet === true, "text-fg-1": props.quiet !== true }}
      style={{
        fontSize: metrics().font,
        lineHeight: metrics().line,
        letterSpacing: metrics().spaced ? -0.022 * metrics().font : 0,
        fontFeatureSettings: props.halved ? '"halt"' : undefined,
        translate: baselineLift(drop(), pixelRatio()),
      }}
    >
      {props.text}
    </Text>
  );
}

function Mark(props: { mark: SentenceMark; quiet?: boolean }) {
  const metrics = Measure();
  const busy = () => "busy" in props.mark;
  const agent = () => ("agent" in props.mark ? props.mark.agent : null);
  const icon = (): IconName => ("icon" in props.mark ? props.mark.icon : "loader");
  const size = () => Math.round(metrics().font * (busy() ? 0.62 : 0.8));
  return (
    <View
      class="shrink-0 items-center justify-center"
      style={{ width: size(), height: size(), marginRight: Math.round(metrics().font * 0.2), translate: [0, Math.round(metrics().font * 0.04)] }}
    >
      <If when={agent()} else={
        <If when={busy()} else={<Image src={icons[icon()]} class="size-full" classList={{ "tint-fg-4": props.quiet === true, "tint-fg-1": props.quiet !== true }} />}>
          <Spinner fill />
        </If>
      }>
        {(kind) => <AgentMark kind={kind()} size={size()} quiet={props.quiet} />}
      </If>
    </View>
  );
}

function Face(props: { unit: SentenceUnit; quiet?: boolean }) {
  return (
    <View class="flex-row items-center">
      <If when={props.unit.mark}>{(mark) => <Mark mark={mark()} quiet={props.quiet} />}</If>
      <Glyphs text={props.unit.text} quiet={props.quiet} />
    </View>
  );
}

function Dots(props: { strong?: boolean }) {
  const metrics = Measure();
  const dot = () => Math.max(2, Math.round(metrics().font * 0.062));
  const period = () => Math.round(metrics().font * 0.19);
  return (
    <View
      class="absolute"
      style={{
        left: Math.round(metrics().font * 0.02),
        right: Math.round(metrics().font * 0.02),
        bottom: Math.round(metrics().font * 0.07),
        height: dot(),
        backgroundImage: `repeating-linear-gradient(90deg, ${token(props.strong ? "fg-3" : "fg-4")} 0 ${dot()}px, transparent ${dot()}px ${period()}px)`,
      }}
    />
  );
}

function Caption(props: { caption: SentenceCaption }) {
  return (
    <View class="absolute left-0 top-full flex-row items-center gap-1.5">
      <If when={props.caption.busy}>
        <Spinner />
      </If>
      <Txt tone={props.caption.failed ? "destructive" : "3"} lines={1}>{props.caption.text}</Txt>
    </View>
  );
}

function Changeable(props: {
  unit: SentenceUnit;
  id: string;
  active: boolean;
  inert: boolean;
  onPress: (id: string, view: ViewRef | undefined) => void;
  onPeek: (id: string | null) => void;
}) {
  const metrics = Measure();
  let view: ViewRef | undefined;
  const usable = () => props.unit.usable ?? 1;
  const partial = () => usable() < 1;
  const pad = () => Math.round(metrics().font * 0.13);
  return (
    <View
      ref={(next: ViewRef) => { view = next; }}
      role="button"
      testID={`sentence-token-${props.id}`}
      accessibilityLabel={props.unit.text}
      accessibilityState={{ expanded: props.active }}
      focusable={!props.inert}
      disabled={props.inert}
      onPress={() => props.onPress(props.id, view)}
      onMouseEnter={() => props.onPeek(props.id)}
      onMouseLeave={() => props.onPeek(null)}
      onFocusIn={() => props.onPeek(props.id)}
      onFocusOut={() => props.onPeek(null)}
      class={`group relative flex-row items-center ${corner.row} ${focusRing}`}
    >
      <View
        class={`absolute bottom-0 bg-surface-3 opacity-0 transition-opacity duration-120 group-hover:opacity-100 group-aria-expanded:opacity-100 ${corner.row}`}
        style={{ top: Math.round(metrics().font * 0.05), left: -pad(), right: -pad() }}
      />
      <View class="relative">
        <View classList={{ invisible: !partial() }}><Face unit={props.unit} quiet /></View>
        <View class="absolute left-0 top-0" style={{
          clipPath: `inset(-30% ${Math.round((1 - usable()) * 100)}% -30% -10%)`,
          transitionProperty: "clip-path",
          transitionDuration: partial() ? 320 : 550,
          transitionTimingFunction: partial() ? "linear" as const : SOFT,
        }}>
          <Face unit={props.unit} />
        </View>
      </View>
      <Dots />
      <If when={props.inert || props.active ? undefined : props.unit.caption}>{(caption) => <Caption caption={caption()} />}</If>
    </View>
  );
}

function Blank() {
  const metrics = Measure();
  return (
    <View class="relative" style={{ width: Math.round(metrics().font * 3.2), height: metrics().line }}>
      <Dots strong />
    </View>
  );
}

function Caret(props: { idle: boolean }) {
  const metrics = Measure();
  const beat = loopedValue(() => props.idle, 1, 1100);
  return (
    <View
      class={`absolute left-0 bg-fg-1 ${corner.cell}`}
      style={{
        top: Math.round(metrics().font * 0.14),
        width: Math.max(2, Math.round(metrics().font * 0.065)),
        height: Math.round(metrics().font * 1.02),
        opacity: beat.interpolate({ inputRange: [0, 0.5, 0.5001, 1], outputRange: [1, 1, 0, 0] }),
      }}
    />
  );
}

function Unit(props: {
  unit: SentenceUnit;
  next: SentenceUnit | undefined;
  pen: Pen;
  carried: boolean;
  caret: boolean;
  open: string | null;
  onToken: (id: string, view: ViewRef | undefined) => void;
  onPeek: (id: string | null) => void;
}) {
  const metrics = Measure();
  const phase = () => props.pen.phase(props.unit.key);
  const special = (unit: SentenceUnit | undefined) => unit !== undefined && (unit.token !== undefined || unit.mark !== undefined || unit.blank === true);
  const latin = () => !metrics().spaced && props.unit.ink === true && !props.unit.mark && /^[A-Za-z0-9]+$/.test(props.unit.text);
  const margins = () => {
    const em = metrics().font;
    if (metrics().spaced) return { marginRight: Math.round(em * 0.26) };
    if (latin()) return { marginHorizontal: Math.round(em * 0.14) };
    const airy = props.next !== undefined && ((special(props.next) && !special(props.unit)) || (special(props.unit) && !props.unit.tail));
    return { marginRight: airy ? Math.round(em * 0.17) : 0 };
  };
  const dimmed = () => props.open !== null && props.unit.token !== props.open;
  const slide = () => ({
    translate: [phase() === "wait" ? "0%" : "100%", 0] as [string, number],
    transitionProperty: "transform",
    transitionDuration: phase() === "writing" ? props.pen.cost(props.unit.key) : 0,
    transitionTimingFunction: "linear" as const,
  });
  return (
    <View
      class="relative flex-row items-center transition-opacity duration-150"
      classList={{ "opacity-30": dimmed() }}
      style={{ height: metrics().line, ...margins() }}
    >
      <If when={props.unit.lead}>
        {(lead) => <View style={{ marginRight: Math.round(metrics().font * (metrics().spaced ? 0.26 : 0.17)) }}><Glyphs text={lead()} quiet /></View>}
      </If>
      <If when={props.unit.token} else={
        <If when={props.unit.blank} else={<Face unit={props.unit} quiet={!props.unit.ink && !props.unit.mark} />}><Blank /></If>
      }>
        {(id) => <Changeable unit={props.unit} id={id()} active={props.open === id()} inert={phase() === "wait"} onPress={props.onToken} onPeek={props.onPeek} />}
      </If>
      <If when={props.unit.tail}>
        {(tail) => (
          <View style={{ marginRight: metrics().spaced ? 0 : Math.round(metrics().font * 0.2) }}>
            <Glyphs text={tail()} quiet halved={!metrics().spaced} />
          </View>
        )}
      </If>
      <If when={phase() !== "written"}>
        <View class="pointer-events-none absolute inset-0 overflow-hidden">
          <View class="absolute inset-0 bg-background" style={slide()} />
        </View>
      </If>
      <View class="pointer-events-none absolute inset-0" style={props.unit.blank ? undefined : slide()}>
        <If when={props.carried && props.caret && props.open === null}>
          <View class="absolute inset-y-0" style={{ left: phase() === "wait" || props.unit.blank ? 0 : Math.round(metrics().font * 0.05) }}>
            <Caret idle={phase() !== "writing" && !props.pen.writing()} />
          </View>
        </If>
      </View>
    </View>
  );
}

export function Sentence(props: {
  lines: SentenceLine[];
  pen: Pen;
  spaced: boolean;
  instant: boolean;
  caret?: boolean;
  open: string | null;
  testID?: string;
  onToken: (id: string, view: ViewRef | undefined) => void;
  onPeek: (id: string | null) => void;
}) {
  const metrics = computed((): Metrics => {
    const font = sentenceSize();
    return { font, line: Math.round(font * 1.3), spaced: props.spaced };
  });
  const flat = computed(() => props.lines.flatMap((line) => line.units));
  const signature = computed(() => props.lines.map((line) => line.units.map((unit) => `${unit.key}:${unit.lead ?? ""}${unit.text}${unit.tail ?? ""}`).join("|")).join("/"));
  watch(signature, () => {
    const planned: Planned[] = [];
    for (const line of untracked(() => props.lines)) {
      line.units.forEach((unit, index) => {
        const opening = planned.length === 0 ? 90 : 150;
        planned.push({ key: unit.key, cost: unitCost(unit, props.spaced), lead: index === 0 ? opening : 0 });
      });
    }
    props.pen.plan(planned, untracked(() => props.instant) || !untracked(motionEnabled));
  });
  const carrier = computed(() => {
    const units = flat();
    const writing = units.filter((unit) => props.pen.phase(unit.key) === "writing").pop();
    if (writing) return writing.key;
    const written = units.filter((unit) => props.pen.phase(unit.key) === "written").pop();
    return (written ?? units[0])?.key;
  });
  const spoken = () => {
    const gap = props.spaced ? " " : "";
    return flat().flatMap((unit) => [unit.lead ?? "", `${unit.text}${unit.tail ?? ""}`]).filter(Boolean).join(gap);
  };
  const settle = glide(signature, undefined, 480);
  return (
    <Measure.Provider value={metrics}>
      <View ref={settle} testID={props.testID} accessibilityLabel={spoken()} class="w-full">
        <Each of={props.lines} key={(line) => line.key}>
          {(line) => (
            <View class="w-full flex-row flex-wrap items-center">
              <Each of={line().units} key={(unit) => unit.key}>
                {(unit, index) => (
                  <Unit unit={unit()} next={line().units[index() + 1]} pen={props.pen} carried={carrier() === unit().key} caret={props.caret !== false}
                    open={props.open} onToken={props.onToken} onPeek={props.onPeek} />
                )}
              </Each>
            </View>
          )}
        </Each>
      </View>
    </Measure.Provider>
  );
}
