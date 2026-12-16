import {
  batch,
  Canvas,
  cleanup,
  computed,
  createAnimatedValue,
  createMotion,
  LayoutAnimation,
  reduceMotion,
  signal,
  token,
  untracked,
  View,
  type AnimatedValue,
  type CanvasPaint,
  type JSX,
  type Motion,
  type MotionSpec,
  type ViewRef,
} from "nsh";
import { Collapsible } from "nsh/base";
import { clamp } from "../lib/collections";
import { watch } from "../lib/reactive";
import { later } from "../lib/timers";
import { Icon } from "./Icon";
import type { Tone } from "./styles";

export const springs = {
  snap: { stiffness: 1219, damping: 70, mass: 1 },
  brisk: { stiffness: 685, damping: 52, mass: 1 },
  smooth: { stiffness: 386, damping: 39, mass: 1 },
  lively: { stiffness: 342, damping: 28, mass: 1 },
  pop: { stiffness: 439, damping: 25, mass: 1 },
  instant: { stiffness: 100000, damping: 632, mass: 1 },
} as const;

export type SpringName = keyof typeof springs;

export const ease: Record<SpringName, string> = {
  snap: "ease-spring-[1219,70]",
  brisk: "ease-spring-[685,52]",
  smooth: "ease-spring-[386,39]",
  lively: "ease-spring-[342,28]",
  pop: "ease-spring-[439,25]",
  instant: "ease-spring-[100000,632]",
};

const holds = signal(0);

export function settle(ms = 180): void {
  holds.set(untracked(holds) + 1);
  later(ms, () => holds.set(untracked(holds) - 1));
}

const settling = () => holds() > 0;
export const moving = () => !settling() && !reduceMotion();

const unset = Symbol("unset");

function changes<T>(source: () => T, act: (value: T) => void): void {
  let previous = untracked(source);
  watch(source, (value) => {
    const before = previous;
    previous = value;
    if (!Object.is(before, value)) act(value);
  });
}

export function settleOn(source: () => unknown, ms?: number): void {
  changes(source, () => settle(ms));
}

function changeGate(identity: () => unknown, change: () => unknown): () => boolean {
  let previous: unknown = unset;
  const gate = computed(() => {
    change();
    const current = identity();
    const same = previous === current;
    previous = current;
    return same && moving();
  });
  untracked(gate);
  return gate;
}

export type Disclosure = {
  open: () => boolean;
  animate: () => boolean;
  toggle: () => void;
  set: (open: boolean) => void;
};

export function disclosure(initial = false): Disclosure {
  const open = signal(initial);
  const animate = signal(false);
  return {
    open: () => open(),
    animate: () => animate(),
    toggle: () => batch(() => {
      animate.set(true);
      open.set(!untracked(open));
    }),
    set: (value) => batch(() => {
      animate.set(false);
      open.set(value);
    }),
  };
}

function revealSpring(open: boolean, animate: boolean) {
  if (!animate) return springs.instant;
  return open ? springs.smooth : springs.brisk;
}

function sequenced(open: () => boolean, animate: () => boolean): { open: () => boolean; spring: () => (typeof springs)[SpringName] } {
  const shown = signal(untracked(open));
  const spring = signal<(typeof springs)[SpringName]>(springs.instant);
  watch(open, (next) => {
    if (next === untracked(shown)) return;
    spring.set(revealSpring(next, untracked(animate)));
    void Promise.resolve().then(() => shown.set(next));
  });
  return { open: () => shown(), spring: () => spring() };
}

export function Reveal(props: { open: boolean; animate?: boolean; content: JSX.Element; children?: JSX.Element; class?: string }) {
  const state = sequenced(() => props.open, () => props.animate === true && moving());
  let opened = false;
  const ever = computed(() => (opened = opened || state.open()));
  return (
    <Collapsible
      revealSpring={state.spring()}
      reveal
      open={state.open()}
      class={props.class}
      content={<If when={ever()}>{props.content}</If>}
    >
      {props.children}
    </Collapsible>
  );
}

export function Chevron(props: { open: boolean; size: 12 | 14 | 16 | 18; tone?: Tone; hoverTone?: "1" | "2"; testID?: string }) {
  return (
    <View testID={props.testID} class={`shrink-0 items-center justify-center transition-transform ${ease.snap}`} classList={{ "rotate-90": props.open }}>
      <If when={props.size === 12} else={<Icon name="chevron-right" size={props.size === 12 ? 14 : props.size} tone={props.tone ?? "3"} hoverTone={props.hoverTone} />}>
        <Icon name="chevron-right" size={12} tone={props.tone ?? "3"} hoverTone={props.hoverTone} />
      </If>
    </View>
  );
}

export function Spinner(props: { tone?: Tone; size?: 14 | 16; label?: string; testID?: string }) {
  return (
    <View testID={props.testID} accessibilityLabel={props.label} class="shrink-0 items-center justify-center animate-spin">
      <Icon name="loader" size={props.size ?? 14} tone={props.tone ?? "3"} />
    </View>
  );
}

export function ProgressRing(props: {
  percent?: number | null;
  testID?: string;
  stroke?: CanvasPaint;
  thickness?: number;
  divisions?: number;
}) {
  const top = -Math.PI / 2;
  const turn = Math.PI * 2;
  const waiting = () => props.percent == null;
  const end = animatedValue(() => top + turn * clamp((props.percent ?? 0) / 100, 0, 1), waiting);
  const angle = loopedValue(waiting, turn, 1100);
  return (
    <Canvas
      testID={props.testID}
      class="pointer-events-none absolute inset-0"
      draw={(cx, size) => {
        const x = size.width / 2;
        const y = size.height / 2;
        const radius = Math.min(x, y) - (props.thickness ? props.thickness / 2 + 1 : 3);
        if (radius <= 0) return;
        cx.lineWidth = props.thickness ?? 1.5;
        if (props.divisions) {
          const step = turn * radius / props.divisions;
          cx.setLineDash([step * 0.72, step * 0.28]);
        }
        cx.strokeStyle = token("line-2");
        cx.beginPath();
        cx.arc(x, y, radius, top, top + turn);
        cx.stroke();
        if (props.percent === 0) return;
        if (!props.divisions) cx.lineCap = "round";
        cx.strokeStyle = props.stroke ?? token("focus");
        cx.beginPath();
        if (waiting()) {
          cx.translate(x, y);
          cx.rotate(angle);
          cx.arc(0, 0, radius, top, top + turn * 0.3);
          cx.moveTo(0, radius);
          cx.arc(0, 0, radius, top + Math.PI, top + Math.PI + turn * 0.1);
        } else {
          cx.arc(x, y, radius, top, end);
        }
        cx.stroke();
      }}
    />
  );
}

export type SwapKind = "pop" | "fade" | "rise" | "drop" | "forward" | "back";

const swaps: Record<SwapKind, MotionSpec> = {
  pop: { duration: 280, easing: "easeOut", keyframes: { opacity: [0, 1, 1], scale: [0.55, 1.08, 1] } },
  fade: { duration: 180, easing: "easeOut", keyframes: { opacity: [0, 1] } },
  rise: { duration: 220, easing: [0.2, 0.8, 0.2, 1], keyframes: { opacity: [0, 1], translateY: [6, 0] } },
  drop: { duration: 220, easing: [0.2, 0.8, 0.2, 1], keyframes: { opacity: [0, 1], translateY: [-6, 0] } },
  forward: { duration: 280, easing: [0.2, 0.8, 0.2, 1], keyframes: { opacity: [0, 1], translateX: [26, 0] } },
  back: { duration: 280, easing: [0.2, 0.8, 0.2, 1], keyframes: { opacity: [0, 1], translateX: [-26, 0] } },
};

export function Swap(props: { value: unknown; kind?: SwapKind | ((next: unknown, previous: unknown) => SwapKind); identity?: unknown; class?: string; children: JSX.Element }) {
  const motion = createMotion();
  const animate = changeGate(() => props.identity, () => props.value);
  let previous: unknown = unset;
  watch(() => props.value, (value) => {
    const before = previous;
    previous = value;
    if (before === unset || before === value || !untracked(animate)) return;
    const kind = typeof props.kind === "function" ? props.kind(value, before) : props.kind ?? "pop";
    void motion.play(swaps[kind]);
  });
  return <View class={props.class} style={motion.style}>{props.children}</View>;
}

export function Pop(props: { class?: string; children?: JSX.Element; testID?: string }) {
  const motion = createMotion({ enter: untracked(moving) ? swaps.pop : undefined });
  return <View testID={props.testID} class={props.class} style={motion.style}>{props.children}</View>;
}

export type ArrivalKind = "drop" | "rise";

const rowSpring = "brisk";
const rowEntry = { opacity: [0, 1], translateY: [-4, 0] };

const arrivals: Record<ArrivalKind, MotionSpec> = {
  drop: { spring: springs[rowSpring], keyframes: rowEntry },
  rise: { duration: 340, easing: [0.2, 0.8, 0.2, 1], keyframes: { opacity: [0, 1], translateY: [12, 0], scale: [0.98, 1] } },
};

export function rowReveal(open: () => boolean) {
  const opacity = animatedValue(() => open() ? 1 : 0, undefined, rowSpring);
  const translateY = opacity.interpolate({ inputRange: rowEntry.opacity, outputRange: rowEntry.translateY });
  return { opacity, transform: [{ translateY }] };
}

export function arrival(arriving: boolean | undefined, kind: ArrivalKind = "drop"): MotionSpec | undefined {
  return arriving && untracked(moving) ? arrivals[kind] : undefined;
}

const leave: MotionSpec = { duration: 150, easing: "easeIn", keyframes: { opacity: [1, 0], scale: [1, 0.98] } };

export function departure(motion: Motion, leaving: () => boolean): void {
  changes(leaving, (gone) => {
    if (!gone) motion.reset();
    else if (untracked(moving)) void motion.play(leave);
  });
}

export function rowMotion(entry: () => { arriving: boolean; leaving: boolean }): Motion {
  const motion = createMotion({ enter: arrival(untracked(entry).arriving) });
  departure(motion, () => entry().leaving);
  return motion;
}

const floatIn: MotionSpec = { duration: 200, easing: [0.2, 0.8, 0.2, 1], keyframes: { opacity: [0, 1], scale: [0.96, 1] } };

export function Float(props: { enter: boolean; leaving?: boolean; pressThrough?: boolean; origin?: string; class?: string; testID?: string; children: JSX.Element }) {
  const motion = createMotion({ enter: props.enter && untracked(moving) ? floatIn : undefined });
  departure(motion, () => props.leaving === true);
  return (
    <View testID={props.testID} class={props.class} style={{ ...motion.style, transformOrigin: props.origin ?? "top right", pointerEvents: props.pressThrough ? "box-none" : "auto" }}>
      {props.children}
    </View>
  );
}

export function linger<T>(value: () => T | null, ms = 150): { shown: () => T | null; leaving: () => boolean } {
  const shown = signal<T | null>(untracked(value));
  const leaving = signal(false);
  let stop: (() => void) | undefined;
  cleanup(() => stop?.());
  const settleTo = (next: T | null) => batch(() => {
    leaving.set(false);
    shown.set(next);
  });
  watch(value, (next) => {
    stop?.();
    stop = undefined;
    if (next !== null || untracked(shown) === null) return settleTo(next);
    if (!untracked(moving)) return settleTo(null);
    leaving.set(true);
    stop = later(ms, () => settleTo(null));
  });
  return { shown: () => shown(), leaving: () => leaving() };
}

export type Kept<T> = { item: T; leaving: boolean; arriving: boolean };

type Gone<T> = { item: T; index: number; after: string | null };

export function retain<T>(items: () => T[], key: (item: T) => string, identity?: () => unknown): () => Kept<T>[] {
  const expired = signal(0);
  const timers = new Map<string, () => void>();
  const gone = new Map<string, Gone<T>>();
  const seen = new Set<string>();
  let previous: T[] = [];
  let previousIdentity: unknown = unset;
  cleanup(() => timers.forEach((stop) => stop()));
  const drop = (id: string) => {
    timers.get(id)?.();
    timers.delete(id);
    gone.delete(id);
  };
  return computed(() => {
    expired();
    const next = items();
    const present = new Set(next.map(key));
    for (const id of gone.keys()) if (present.has(id)) drop(id);
    const currentIdentity = identity?.();
    const animate = currentIdentity === previousIdentity && untracked(moving);
    previousIdentity = currentIdentity;
    previous.forEach((item, index) => {
      const id = key(item);
      if (present.has(id) || gone.has(id)) return;
      if (!animate) {
        seen.delete(id);
        return;
      }
      const earlier = previous[index - 1];
      gone.set(id, { item, index, after: earlier === undefined ? null : key(earlier) });
      timers.set(id, later(160, () => {
        drop(id);
        seen.delete(id);
        expired.set(untracked(expired) + 1);
      }));
    });
    previous = next;
    const filled = seen.size > 0;
    const list: Kept<T>[] = next.map((item) => ({ item, leaving: false, arriving: animate && filled && !seen.has(key(item)) }));
    for (const id of present) seen.add(id);
    for (const entry of gone.values()) {
      const anchor = entry.after === null ? 0 : list.findIndex((kept) => key(kept.item) === entry.after) + 1;
      const index = entry.after !== null && anchor === 0 ? Math.min(entry.index, list.length) : anchor;
      list.splice(index, 0, { item: entry.item, leaving: true, arriving: false });
    }
    return list;
  });
}

const appear: MotionSpec = { duration: 240, easing: [0.2, 0.8, 0.2, 1], keyframes: { opacity: [0, 1], translateY: [6, 0] } };
const vanish: MotionSpec = { duration: 120, easing: "easeIn", keyframes: { opacity: [1, 0], translateY: [0, 4] } };
const refresh: MotionSpec = { duration: 200, easing: "easeOut", keyframes: { opacity: [0.2, 1], translateY: [3, 0] } };

export function Presence<T>(props: {
  when: T | null | undefined | false | "";
  identity?: unknown;
  swap?: unknown;
  class?: string;
  contentClass?: string;
  children: (value: () => T) => JSX.Element;
}) {
  let last: T | undefined;
  const shown = computed(() => {
    const value = props.when;
    if (value) last = value as T;
    return last;
  });
  const open = () => Boolean(props.when);
  const animate = changeGate(() => props.identity, open);
  const swapping = changeGate(() => props.identity, () => props.swap);
  const motion = createMotion();
  changes(open, (visible) => {
    if (!untracked(animate)) {
      motion.reset();
      return;
    }
    void motion.play(visible ? appear : vanish);
  });
  let previousSwap: unknown = unset;
  watch(() => props.swap, (value) => {
    const before = previousSwap;
    previousSwap = value;
    if (before === unset || before === value || !untracked(open) || !untracked(swapping)) return;
    void motion.play(refresh);
  });
  return (
    <Collapsible
      class={props.class}
      revealSpring={revealSpring(open(), animate())}
      reveal
      open={open()}
      content={
        <View class={props.contentClass} classList={{ "pointer-events-none": !open() }} accessibilityElementsHidden={!open()} style={motion.style}>
          <If when={shown()}>{(value) => props.children(value)}</If>
        </View>
      }
    />
  );
}

const layoutSpring = (spring: SpringName) => ({ type: "spring" as const, ...springs[spring] });

export function glide(change: () => unknown, identity?: () => unknown, spring: SpringName = "brisk"): (view: ViewRef) => void {
  let target: ViewRef | undefined;
  const animate = changeGate(identity ?? (() => true), change);
  changes(change, () => {
    if (untracked(animate)) target?.animateLayout(layoutSpring(spring));
  });
  return (view) => {
    target = view;
  };
}

export function animatedValue(value: () => number, identity?: () => unknown, spring: SpringName | (() => SpringName) = "smooth"): AnimatedValue {
  let current = untracked(value);
  const node = createAnimatedValue(current);
  const animate = changeGate(identity ?? (() => true), value);
  watch(value, (next) => {
    const go = untracked(animate);
    if (next === current) return;
    current = next;
    if (go) void node.spring(next, springs[typeof spring === "function" ? spring() : spring]);
    else node.set(next);
  });
  return node;
}

export function crossfade<T>(value: () => T, duration = 380): { previous: () => T; progress: AnimatedValue } {
  const previous = signal(untracked(value));
  const progress = createAnimatedValue(1);
  let current = untracked(value);
  changes(value, (next) => {
    previous.set(current);
    current = next;
    if (!untracked(moving)) return progress.set(1);
    progress.set(0);
    void progress.timing(1, { duration, easing: "linear" });
  });
  return { previous: () => previous(), progress };
}

export function loopedValue(active: () => boolean, end: number, duration: number): AnimatedValue {
  const node = createAnimatedValue(0);
  watch(computed(() => active() && !reduceMotion()), (run) => {
    if (!run) return;
    void node.keyframes([0, end], { duration, easing: "linear", iterations: "infinite" });
    return () => node.set(0);
  });
  return node;
}

const band = 12;
const bandMask = "linear-gradient(to right, transparent, black, transparent)";

const canShimmer = () => !reduceMotion();

let sweepPhase: AnimatedValue | undefined;
let sweeps = 0;

function sharedPhase(): AnimatedValue {
  const phase = (sweepPhase ??= createAnimatedValue(0));
  if (sweeps++ === 0) void phase.keyframes([0, 1.45], { duration: 2400, easing: "linear", iterations: "infinite", frameRate: 30 });
  cleanup(() => {
    if (--sweeps === 0) void phase.stop();
  });
  return phase;
}

function Sweep(props: { class?: string; children: JSX.Element }) {
  const width = signal(0);
  const phase = sharedPhase();
  const offset = computed(() => phase.interpolate({ inputRange: [0, 1], outputRange: [-band, width()] }));
  return (
    <View class={props.class}>
      <View class="min-w-0 opacity-50" onLayout={(event) => width.set(event.bounds.size.width)}>
        {props.children}
      </View>
      <View
        accessibilityElementsHidden
        class="pointer-events-none absolute inset-y-0 left-0 overflow-hidden"
        style={{ width: band, maskImage: bandMask, transform: [{ translateX: offset() }] }}
      >
        <View class="absolute inset-y-0 left-0" style={{ width: width(), transform: [{ translateX: offset().mul(-1) }] }}>
          {props.children}
        </View>
      </View>
    </View>
  );
}

export function Shimmer(props: { active: boolean; value: string; class?: string; children: JSX.Element }) {
  return (
    <If when={props.active && canShimmer()} else={props.children}>
      <Each of={[props.value]} key={(value) => value}>
        {() => <Sweep class={props.class}>{props.children}</Sweep>}
      </Each>
    </If>
  );
}

export function layoutNext(spring: SpringName = "smooth"): void {
  if (!untracked(moving)) return;
  LayoutAnimation.configureNext({
    duration: 320,
    update: { type: "spring", ...springs[spring] },
    create: { type: "easeOut", property: "opacity", duration: 200, delay: 40 },
    delete: { type: "easeIn", property: "opacity", duration: 110 },
  });
}
