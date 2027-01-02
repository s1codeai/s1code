import {
  Animated,
  Canvas,
  cleanup,
  computed,
  createAnimatedValue,
  context,
  createMotion,
  Image,
  lifecycle,
  reduceMotion,
  signal,
  token,
  untracked,
  View,
  type AnimatedValue,
  type CanvasPaint,
  type JSX,
  type LayoutAnimationAnimation,
  type MotionSpec,
  type ViewRef,
  type ViewStyle,
} from "nsh";
import { Collapsible } from "nsh/base";
import { clamp } from "../lib/collections";
import { latest, slow, watch } from "../lib/reactive";
import { later, pending } from "../lib/timers";
import { Icon } from "./Icon";
import { icons } from "./icons";
import { classes, tintTone, type Tone } from "./styles";

export const springs = {
  snap: { stiffness: 1219, damping: 70, mass: 1 },
  brisk: { stiffness: 685, damping: 52, mass: 1 },
  smooth: { stiffness: 386, damping: 39, mass: 1 },
  gentle: { stiffness: 120, damping: 22, mass: 1 },
} as const;

export type SpringName = keyof typeof springs;

export const ease: Record<SpringName, string> = {
  snap: "ease-spring-[1219,70]",
  brisk: "ease-spring-[685,52]",
  smooth: "ease-spring-[386,39]",
  gentle: "ease-spring-[120,22]",
};

const holds = signal(0);

export function settle(ms = 180): void {
  holds.set(untracked(holds) + 1);
  later(ms, () => holds.set(untracked(holds) - 1));
}

const settling = () => holds() > 0;
export const motionEnabled = () => !reduceMotion() && lifecycle() !== "background";
export const moving = () => !settling() && motionEnabled();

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

export const turn = "transition-transform duration-120 ease-out";
export const popupFade = "transition-opacity duration-90 ease-out";
export const popupStart = () => reduceMotion() ? undefined : "opacity-80";

const easeOut = (duration: number): LayoutAnimationAnimation => ({
  type: "bezier", duration, bezier: [0.165, 0.84, 0.44, 1],
});

export function disclosure(initial = false) {
  const open = signal(initial);
  return { open, set: open.set, toggle: () => open.update((value) => !value) };
}

function revealState(show: () => boolean, animate: () => boolean, closeMs: number, resize?: (duration: number) => void, premounted = false) {
  const mounted = signal(premounted || untracked(show));
  const visible = signal(untracked(show));
  const step = pending();
  changes(show, (open) => {
    step.cancel();
    if (!animate()) {
      mounted.set(open);
      visible.set(open);
      return;
    }
    if (open) {
      const expand = () => {
        if (animate()) resize?.(180);
        visible.set(true);
      };
      if (mounted()) expand();
      else {
        mounted.set(true);
        step.frame(expand);
      }
    } else {
      resize?.(closeMs);
      visible.set(false);
      step.after(closeMs, () => mounted.set(false));
    }
  });
  return { mounted, visible };
}

export function Reveal(props: { open: boolean; animate?: boolean; content: JSX.Element; class?: string }) {
  let clip: ViewRef | undefined;
  const { mounted, visible } = revealState(() => props.open, () => props.animate === true && moving(), 150, (ms) => clip?.animateLayout(easeOut(ms)));
  const opened = computed<boolean>((previous: boolean | undefined) => previous || mounted());
  return (
    <View
      ref={(view) => { clip = view; }}
      class={`overflow-hidden ${props.class ?? ""}`}
      classList={{ "h-0 pointer-events-none": !visible() }}
      disabled={!visible()}
      accessibilityElementsHidden={!visible()}
    >
      <Collapsible open={mounted()} content={<If when={opened()}>{props.content}</If>} />
    </View>
  );
}

export function Grow(props: { open: boolean; origin: string; class?: string; children: JSX.Element }) {
  const { mounted, visible } = revealState(() => props.open, motionEnabled, 140);
  const duration = () => visible() ? 200 : 140;
  return (
    <If when={mounted()}>
      <View class={props.class} accessibilityElementsHidden={!props.open} style={{
        opacity: visible() ? 1 : 0,
        transform: [{ scale: visible() ? 1 : 0.9 }],
        transformOrigin: props.origin,
        pointerEvents: props.open ? "auto" : "none",
        transitionProperty: "opacity, transform",
        transitionDuration: motionEnabled() ? duration() : 0,
        transitionTimingFunction: "cubic-bezier(0.165, 0.84, 0.44, 1)",
      }}>
        {props.children}
      </View>
    </If>
  );
}

export const foldMs = 260;
const foldCurve = [0.18, 0.74, 0.23, 1] as const;
const foldLayout: LayoutAnimationAnimation = { type: "bezier", duration: foldMs, bezier: [...foldCurve] };
const fadeMs = { in: 130, out: 110 } as const;

const foldStyle = (visible: boolean, duration: number, delay = 0): ViewStyle => ({
  opacity: visible ? 1 : 0,
  transform: [{ translateX: visible ? 0 : -7 }],
  filter: visible ? "none" : "blur(1.5px)",
  transitionProperty: "opacity, transform, filter",
  transitionDuration: motionEnabled() ? duration : 0,
  transitionDelay: motionEnabled() ? delay : 0,
  transitionTimingFunction: `cubic-bezier(${foldCurve.join(", ")})`,
});

const atRest: ViewStyle = { transitionProperty: "transform", transitionDuration: 0 };

export function foldSlide(by: number | undefined): ViewStyle {
  if (by === undefined) return atRest;
  return {
    transform: [{ translateY: by }],
    transitionProperty: "transform",
    transitionDuration: motionEnabled() ? foldMs : 0,
    transitionTimingFunction: `cubic-bezier(${foldCurve.join(", ")})`,
  };
}

export function FoldCount(props: { open: boolean; class: string; children: JSX.Element }) {
  let box: ViewRef | undefined;
  const { mounted, visible } = revealState(() => !props.open, motionEnabled, foldMs, () =>
    box?.animateLayout(foldLayout));
  return (
    <If when={mounted()}>
      <View
        ref={(view) => { box = view; }}
        class="pointer-events-none shrink-0 flex-row"
        classList={{ "w-0": !visible() }}
        accessibilityElementsHidden={props.open}
      >
        <View class={`shrink-0 ${props.class}`} style={foldStyle(visible(), foldMs)}>
          {props.children}
        </View>
      </View>
    </If>
  );
}

export function calmUntil(identity: () => unknown): () => boolean {
  let seen = untracked(identity);
  const step = pending();
  watch(identity, (next) => step.frame(() => { seen = next; }));
  return () => Object.is(seen, untracked(identity)) && untracked(moving);
}

export function FoldRow(props: { open: boolean; arriving?: boolean; animate?: () => boolean; testID?: string; children: JSX.Element }) {
  let box: ViewRef | undefined;
  const here = signal(untracked(() => props.arriving) !== true);
  const arrive = pending();
  if (!untracked(here)) arrive.frame(() => here.set(true));
  const { mounted, visible } = revealState(() => props.open && here(), () => motionEnabled() && props.animate?.() !== false, foldMs,
    () => box?.animateLayout(foldLayout), !untracked(here));
  return (
    <If when={mounted()}>
      <View
        ref={(view) => { box = view; }}
        testID={props.testID}
        class="w-full shrink-0 justify-end overflow-hidden"
        classList={{ "h-0 pointer-events-none": !visible() }}
        disabled={!props.open}
        accessibilityElementsHidden={!props.open}
      >
        <View class="w-full shrink-0" style={{
          opacity: visible() ? 1 : 0,
          transitionProperty: "opacity",
          transitionDuration: motionEnabled() ? fadeMs[visible() ? "in" : "out"] : 0,
          transitionTimingFunction: "ease-out",
        }}>
          {props.children}
        </View>
      </View>
    </If>
  );
}

const lineIn: MotionSpec = { duration: 150, delay: 90, easing: "easeOut", keyframes: { opacity: [0, 1] } };

function FoldedLine(props: { play: boolean; children: JSX.Element }) {
  const motion = createMotion({ enter: untracked(() => props.play && motionEnabled()) ? lineIn : undefined });
  return <View class="w-full" style={motion.style}>{props.children}</View>;
}

const foldEase = (at: number) => 1 - (1 - at) ** 4;

function easedHeight(change: () => unknown, before: () => number | undefined, target: () => number | undefined, start?: number) {
  const height = signal(start);
  const step = pending();
  const run = (from: number) => {
    let since: number | undefined;
    const next = () => {
      const to = target();
      if (to !== undefined) since ??= Date.now();
      const at = since === undefined ? 0 : (Date.now() - since) / foldMs;
      if (at >= 1) return height.set(undefined);
      height.set(to === undefined ? from : from + (to - from) * foldEase(at));
      step.frame(next);
    };
    height.set(from);
    step.frame(next);
  };
  if (start !== undefined) run(start);
  changes(change, () => {
    const from = untracked(height) ?? before();
    if (moving() && from !== undefined) return run(from);
    step.cancel();
    height.set(undefined);
  });
  return () => height();
}

export function FoldInto(props: {
  folded: boolean;
  shape?: unknown;
  arrivesFrom?: number;
  room: string;
  frame?: string;
  line?: JSX.Element;
  children: JSX.Element;
}) {
  const start = untracked(() => (moving() && !props.folded ? props.arrivesFrom : undefined));
  const here = signal(start === undefined);
  const arrive = pending();
  if (start !== undefined) arrive.frame(() => here.set(true));
  const { mounted, visible } = revealState(() => !props.folded && here(), moving, foldMs, undefined, start !== undefined);
  const size: { card?: number; line?: number } = {};
  let folded = untracked(() => props.folded);
  const height = easedHeight(
    () => `${props.folded}\n${props.shape}`,
    () => (folded ? size.line : size.card),
    () => {
      folded = untracked(() => props.folded);
      return folded ? size.line : size.card;
    },
    start,
  );
  const fading = (ms: number): ViewStyle => ({
    opacity: visible() ? 1 : 0,
    transitionProperty: "opacity",
    transitionDuration: motionEnabled() ? ms : 0,
    transitionTimingFunction: "ease-out",
  });
  return (
    <View class="relative w-full" classList={{ "overflow-hidden": height() !== undefined }} style={{ height: height() }}>
      <If when={mounted()}>
        <If when={props.frame}>{(frame) => <View class={`pointer-events-none absolute inset-0 ${props.room} ${frame()}`} style={fading(foldMs)} />}</If>
        <View class={`shrink-0 ${props.room}`} classList={{ "absolute inset-x-0 top-0 pointer-events-none": props.folded }} style={fading(fadeMs[visible() ? "in" : "out"])}
          disabled={props.folded} accessibilityElementsHidden={props.folded} onLayout={({ bounds }) => { size.card = bounds.size.height; }}>
          {props.children}
        </View>
      </If>
      <If when={props.folded}>
        <View class="w-full shrink-0" onLayout={({ bounds }) => { size.line = bounds.size.height; }}>
          <FoldedLine play={mounted()}>{props.line}</FoldedLine>
        </View>
      </If>
    </View>
  );
}

type TickPhase = "arriving" | "rest" | "leaving";
type TickEntry<T> = { id: number; value: T; back: boolean; fresh: boolean; leaving: boolean };

const tickStyles: Record<TickPhase, { opacity: number; offset: number; blur: string; duration: number; delay: number; easing: ViewStyle["transitionTimingFunction"] }> = {
  arriving: { opacity: 0, offset: 7, blur: "blur(1.5px)", duration: 0, delay: 0, easing: "linear" },
  rest: { opacity: 1, offset: 0, blur: "none", duration: 240, delay: 40, easing: `cubic-bezier(${foldCurve.join(", ")})` },
  leaving: { opacity: 0, offset: -6, blur: "blur(1px)", duration: 120, delay: 0, easing: "ease-out" },
};

function Tick(props: { entry: TickEntry<unknown>; children: JSX.Element }) {
  const landed = signal(!untracked(() => props.entry.fresh));
  const step = pending();
  if (!untracked(landed)) step.frame(() => landed.set(true));
  const look = () => {
    if (props.entry.leaving) return tickStyles.leaving;
    return landed() ? tickStyles.rest : tickStyles.arriving;
  };
  return (
    <View class="pointer-events-none absolute inset-0 items-center justify-center" accessibilityElementsHidden={props.entry.leaving} style={{
      opacity: look().opacity,
      transform: [{ translateY: props.entry.back ? -look().offset : look().offset }],
      filter: look().blur,
      transitionProperty: "opacity, transform, filter",
      transitionDuration: motionEnabled() ? look().duration : 0,
      transitionDelay: motionEnabled() ? look().delay : 0,
      transitionTimingFunction: look().easing,
    }}>
      {props.children}
    </View>
  );
}

export function Ticker<T>(props: { value: T; swap: string; back?: boolean; animate?: () => boolean; children: (value: () => T) => JSX.Element }) {
  let count = 0;
  const entries = signal<TickEntry<T>[]>([{ id: 0, value: untracked(() => props.value), back: false, fresh: false, leaving: false }]);
  const sweep = pending();
  let swap = untracked(() => props.swap);
  watch(() => [props.swap, props.value] as const, ([next, value]) => {
    if (next === swap) {
      entries.update((list) => list.map((entry) => entry.leaving ? entry : { ...entry, value }));
      return;
    }
    swap = next;
    count += 1;
    const back = props.back === true;
    const play = untracked(motionEnabled) && props.animate?.() !== false;
    const gone = play ? untracked(entries).filter((entry) => !entry.leaving).map((entry) => ({ ...entry, back, leaving: true })) : [];
    entries.set([...gone, { id: count, value, back, fresh: play, leaving: false }]);
    if (play) sweep.after(tickStyles.leaving.duration, () => entries.update((list) => list.filter((entry) => !entry.leaving)));
  });
  return (
    <Each of={entries()} key={(entry) => entry.id}>
      {(entry) => <Tick entry={entry()}>{props.children(() => entry().value)}</Tick>}
    </Each>
  );
}

export function FoldEdge(props: { open: boolean; clip?: boolean; bleed?: boolean; class?: string; children: JSX.Element }) {
  let box: ViewRef | undefined;
  const { mounted, visible } = revealState(() => props.open, motionEnabled, foldMs, () => box?.animateLayout(foldLayout));
  return (
    <If when={mounted()}>
      <View
        ref={(view) => { box = view; }}
        class="shrink-0 flex-row justify-end"
        classList={{ "w-0": !visible(), "-mr-2": props.bleed === true && visible(), "overflow-hidden": props.clip === true }}
        style={{ pointerEvents: props.open ? "auto" : "none" }}
        disabled={!props.open}
        accessibilityElementsHidden={!props.open}
      >
        <View class={`shrink-0 flex-row items-center ${props.class ?? ""}`} style={{
          opacity: visible() ? 1 : 0,
          transitionProperty: "opacity",
          transitionDuration: motionEnabled() ? foldMs : 0,
          transitionTimingFunction: `cubic-bezier(${foldCurve.join(", ")})`,
        }}>
          {props.children}
        </View>
      </View>
    </If>
  );
}

export function FoldSwap(props: { value: unknown; identity?: unknown; class?: string; children: JSX.Element }) {
  const visible = signal(true);
  const step = pending();
  const animate = changeGate(() => props.identity, () => props.value);
  changes(() => props.value, () => {
    step.cancel();
    const play = untracked(animate);
    visible.set(!play);
    if (play) step.frame(() => visible.set(true));
  });
  return <View class={props.class} style={foldStyle(visible(), visible() ? foldMs : 0)}>{props.children}</View>;
}

export type FoldEntry<T> = { value: T; arriving: boolean; leaving: boolean };

export function foldEntries<T extends { id: string }>(held: FoldEntry<T>[], next: T[], animate: boolean): FoldEntry<T>[] {
  const known = new Set(held.map(({ value }) => value.id));
  const merged = next.map((value): FoldEntry<T> => ({ value, arriving: animate && !known.has(value.id), leaving: false }));
  if (!animate) return merged;
  held.forEach((entry, index) => {
    if (merged.some(({ value }) => value.id === entry.value.id)) return;
    const previous = held[index - 1]?.value.id;
    const at = merged.findIndex(({ value }) => value.id === previous) + 1;
    merged.splice(at, 0, { ...entry, leaving: true });
  });
  return merged;
}

export function createFoldList<T extends { id: string }>(source: () => T[], identity: () => unknown): () => FoldEntry<T>[] {
  return foldList(source, changeGate(identity, source));
}

export function foldList<T extends { id: string }>(source: () => T[], animate: () => boolean): () => FoldEntry<T>[] {
  const entries = signal(foldEntries<T>([], untracked(source), false));
  const sweep = pending();
  changes(source, (next) => {
    const merged = foldEntries(untracked(entries), next, untracked(animate));
    entries.set(merged);
    if (merged.some((entry) => entry.leaving)) sweep.after(foldMs, () => entries.update((list) => list.filter((entry) => !entry.leaving)));
  });
  return () => entries();
}

const seedMs = 70;

export type FoldPhase = "seed" | "circle" | "open" | "gone";

const seedStyles: Record<FoldPhase, ViewStyle> = {
  seed: { opacity: 0, transform: [{ scale: 0.5 }], transitionDuration: 0, transitionDelay: 0 },
  circle: { opacity: 1, transform: [{ scale: 1 }], transitionDuration: 110, transitionDelay: 0, transitionTimingFunction: "cubic-bezier(0.2, 0.8, 0.2, 1)" },
  open: { opacity: 1, transform: [{ scale: 1 }], transitionDuration: 110, transitionDelay: 0, transitionTimingFunction: "cubic-bezier(0.2, 0.8, 0.2, 1)" },
  gone: { opacity: 0, transform: [{ scale: 0.6 }], transitionDuration: 145, transitionDelay: 115, transitionTimingFunction: "ease-in" },
};

export const FoldShape = context<{ phase: () => FoldPhase; closed: () => boolean; width: () => number }>({ phase: () => "open", closed: () => false, width: () => 0 });

export function FoldSlot(props: {
  arriving: boolean;
  leaving: boolean;
  flow: unknown;
  identity: unknown;
  settled: () => boolean;
  class: string;
  children: JSX.Element;
}) {
  const phase = signal<FoldPhase>(untracked(() => props.arriving) ? "seed" : "open");
  const width = signal(0);
  const step = pending();
  const closed = () => phase() === "circle" || phase() === "gone";
  changes(() => props.leaving, (leaving) => {
    step.cancel();
    phase.set(leaving ? "gone" : "open");
  });
  const flow = glide(() => `${props.flow}\n${phase()}`, () => props.identity, () => phase() === "circle" || props.settled() ? false : "fold");
  const measure = (next: number) => {
    if (untracked(closed)) return;
    width.set(next);
    if (untracked(phase) === "seed" && !step.waiting()) step.frame(() => {
      phase.set("circle");
      step.after(seedMs, () => phase.set("open"));
    });
  };
  return (
    <View
      ref={flow}
      class={classes("flex-row", props.leaving ? "w-0 shrink-0" : props.class)}
      style={{ pointerEvents: props.leaving ? "none" : "box-none", width: phase() === "circle" ? width() : undefined }}
      accessibilityElementsHidden={props.leaving}
      onLayout={({ bounds }) => measure(bounds.size.width)}
    >
      <View class={closed() ? "shrink-0" : "min-w-0 shrink"} style={{ ...seedStyles[phase()], transitionProperty: "opacity, transform", transformOrigin: "14px 50%" }}>
        <FoldShape.Provider value={{ phase, closed, width }}>{props.children}</FoldShape.Provider>
      </View>
    </View>
  );
}

export function FoldText(props: { class?: string; children: JSX.Element }) {
  const shape = FoldShape();
  const visible = () => shape.phase() === "open";
  return <View class={props.class} style={foldStyle(visible(), visible() ? 240 : 180, visible() ? 20 : 0)}>{props.children}</View>;
}

export function HoverFade(props: { shown: boolean; class?: string; testID?: string; children: JSX.Element }) {
  return (
    <View testID={props.testID} class={`transition-opacity ease-out ${props.class ?? ""}`} classList={{ "duration-150": props.shown, "opacity-0 duration-75": !props.shown }}>
      {props.children}
    </View>
  );
}

export function Chevron(props: { open: boolean; size: 12 | 14 | 16 | 18; tone?: Tone; hoverTone?: "1" | "2"; testID?: string }) {
  return (
    <View testID={props.testID} class={`shrink-0 items-center justify-center ${turn}`} classList={{ "rotate-90": props.open }}>
      <If when={props.size === 12} else={<Icon name="chevron-right" size={props.size === 12 ? 14 : props.size} tone={props.tone ?? "3"} hoverTone={props.hoverTone} />}>
        <Icon name="chevron-right" size={12} tone={props.tone ?? "3"} hoverTone={props.hoverTone} />
      </If>
    </View>
  );
}

export function Spinner(props: { tone?: Tone; size?: 14 | 16; fill?: boolean; label?: string; testID?: string }) {
  return (
    <View
      testID={props.testID}
      accessibilityLabel={props.label}
      class="shrink-0 items-center justify-center"
      classList={{ "animate-spin": motionEnabled(), "size-full": props.fill === true }}
    >
      <If when={props.fill} else={<Icon name="loader" size={props.size ?? 14} tone={props.tone ?? "3"} />}>
        <Image src={icons.loader} class={classes("size-full", tintTone[props.tone ?? "3"])} />
      </If>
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

export function ProgressLine(props: { active: boolean; testID?: string }) {
  const shown = slow(() => props.active);
  const width = signal(0);
  const phase = loopedValue(shown, 1, 1400);
  const offset = computed(() => phase.interpolate({ inputRange: [0, 1], outputRange: [-width() / 3, width()] }));
  return (
    <View class="pointer-events-none absolute inset-x-0 top-0 z-10 h-0.5 overflow-hidden transition-opacity duration-150"
      classList={{ "opacity-0": !shown() }} onLayout={({ bounds }) => width.set(bounds.size.width)}>
      <If when={shown()}>
        <View testID={props.testID} role="progressbar" class="absolute inset-y-0 left-0 bg-focus"
          classList={{ "w-1/3": motionEnabled(), "w-full opacity-50": !motionEnabled() }}
          style={motionEnabled() ? { transform: [{ translateX: offset() }] } : undefined} />
      </If>
    </View>
  );
}

const fade: MotionSpec = { duration: 90, easing: "easeOut", keyframes: { opacity: [0.8, 1] } };

export const landed: MotionSpec = { duration: 700, easing: "easeOut", keyframes: { opacity: [1, 0.35, 1] } };

export function Swap(props: { value: unknown; identity?: unknown; class?: string; children: JSX.Element }) {
  const motion = createMotion();
  const animate = changeGate(() => props.identity, () => props.value);
  changes(() => props.value, () => {
    if (untracked(animate)) void motion.play(fade);
    else motion.reset();
  });
  return <View class={props.class} style={motion.style}>{props.children}</View>;
}

export function Pop(props: { class?: string; children?: JSX.Element; testID?: string }) {
  const motion = createMotion({ enter: arrival(true) });
  return <View testID={props.testID} class={props.class} style={motion.style}>{props.children}</View>;
}

export function arrival(arriving: boolean | undefined): MotionSpec | undefined {
  return arriving && untracked(moving) ? fade : undefined;
}

export function rowMotion(arriving: () => boolean) {
  return createMotion({ enter: arrival(untracked(arriving)) });
}

export const ROW_LEAVE_MS = 250;
const rowLeave: MotionSpec = { duration: 150, easing: "easeOut", keyframes: { opacity: [1, 0] } };
const rowClose: LayoutAnimationAnimation = { type: "bezier", duration: ROW_LEAVE_MS, bezier: [0.25, 0.1, 0.25, 1] };

export function Leaving(props: { when: boolean; children: JSX.Element }) {
  const motion = createMotion();
  const gone = signal(untracked(() => props.when));
  let view: ViewRef | undefined;
  changes(() => props.when, (leaving) => {
    if (leaving && moving()) {
      view?.animateLayout(rowClose);
      void motion.play(rowLeave);
    } else {
      motion.reset();
    }
    gone.set(leaving);
  });
  return (
    <View ref={(next) => { view = next; }} class="w-full" classList={{ "z-10 h-0 pointer-events-none": gone() }} disabled={gone()} accessibilityElementsHidden={gone()}>
      <View class="w-full" classList={{ "absolute inset-x-0 top-0": gone() }} style={motion.style}>
        {props.children}
      </View>
    </View>
  );
}

export function Float(props: { enter: boolean; pressThrough?: boolean; class?: string; testID?: string; children: JSX.Element }) {
  const motion = createMotion({ enter: arrival(props.enter) });
  return (
    <View testID={props.testID} class={props.class} style={{ ...motion.style, pointerEvents: props.pressThrough ? "box-none" : "auto" }}>
      {props.children}
    </View>
  );
}

export function Presence<T>(props: {
  when: T | null | undefined | false | "";
  identity?: unknown;
  swap?: unknown;
  class?: string;
  contentClass?: string;
  children: (value: () => T) => JSX.Element;
}) {
  const shown = () => props.when || undefined;
  const open = () => Boolean(shown());
  const animate = changeGate(() => props.identity, open);
  const motion = createMotion();
  changes(open, (visible) => {
    if (visible && untracked(animate)) void motion.play(fade);
    else motion.reset();
  });
  changes(() => props.swap, () => {
    if (untracked(open) && untracked(animate)) void motion.play(fade);
  });
  return (
    <Collapsible
      class={props.class}
      open={open()}
      content={
        <If when={shown()}>{(value) => (
          <View class={props.contentClass} style={motion.style}>{props.children(value)}</View>
        )}</If>
      }
    />
  );
}

const PAGE_SHIFT = 14;
const pageTurn = (from: number): MotionSpec => ({
  duration: 260, easing: "easeOut", keyframes: { opacity: [0, 1], translateX: [Math.sign(from) * PAGE_SHIFT, 0] },
});

export function Turned(props: { from: number | undefined; class?: string; children: JSX.Element }) {
  const from = untracked(() => props.from);
  const motion = createMotion({ enter: from !== undefined && untracked(moving) ? pageTurn(from) : undefined });
  return <View class={props.class} style={motion.style}>{props.children}</View>;
}

const layoutSpring = (spring: SpringName) => ({ type: "spring" as const, ...springs[spring] });

type GlideSpec = SpringName | number | "fold";

function layoutMotion(spec: GlideSpec): LayoutAnimationAnimation {
  if (spec === "fold") return foldLayout;
  return typeof spec === "number" ? easeOut(spec) : layoutSpring(spec);
}

export function arriving(change: () => unknown, identity: () => unknown, act: () => void): void {
  const animate = changeGate(identity, change);
  changes(change, () => { if (untracked(animate)) act(); });
}

export function glide(change: () => unknown, identity?: () => unknown, motion: GlideSpec | (() => GlideSpec | false) = 140): (view: ViewRef) => void {
  let target: ViewRef | undefined;
  arriving(change, identity ?? (() => true), () => {
    const spec = typeof motion === "function" ? motion() : motion;
    if (spec) target?.animateLayout(layoutMotion(spec));
  });
  return (view) => {
    target = view;
  };
}

const morphMs = 300;
const morphCurve = [0.2, 0.8, 0.2, 1] as const;

const morphFade = 100;

type Fold = { x: number; y: number; bottom: number };
type MorphPose = { flow: "rest" | "panel"; rest: boolean; panel: boolean; fold: Fold | null; moving: boolean; fading: boolean };

const unfolded: Fold = { x: 0, y: 0, bottom: -24 };
const morphStill = (open: boolean): MorphPose => ({ flow: open ? "panel" : "rest", rest: !open, panel: open, fold: null, moving: false, fading: false });

export function Morph(props: {
  open: boolean;
  identity: unknown;
  class?: string;
  tint: string;
  rest: (surface: (view: ViewRef) => void) => JSX.Element;
  children: () => JSX.Element;
}) {
  let box: ViewRef | undefined;
  let surface: ViewRef | undefined;
  let panel: ViewRef | undefined;
  const pose = signal(morphStill(untracked(() => props.open)));
  const animate = changeGate(() => props.identity, () => props.open);
  const step = pending();
  const run = latest();
  const measureFold = async (): Promise<Fold | null> => {
    const [cell, from, to] = await Promise.all([box?.measure(), surface?.measure(), panel?.measure()]);
    if (!cell || !from || !to) return null;
    return {
      x: from.pagePosition.x - cell.pagePosition.x,
      y: from.pagePosition.y - cell.pagePosition.y,
      bottom: to.bounds.size.height - from.bounds.size.height,
    };
  };
  const play = (open: boolean) => {
    const current = run();
    const rest = morphStill(open);
    const playing = { rest: true, panel: true, fading: false };
    pose.set({ ...playing, flow: open ? "rest" : "panel", fold: open ? null : unfolded, moving: false });
    step.frame(() => void measureFold().then((fold) => {
      if (!current()) return;
      if (!fold) return pose.set(rest);
      if (open) pose.update((now) => ({ ...now, fold }));
      step.frame(() => step.frame(() => {
        box?.animateLayout({ type: "bezier", duration: morphMs, bezier: [...morphCurve] });
        pose.set({ ...playing, flow: rest.flow, fold: open ? unfolded : fold, moving: true });
        if (open) return step.after(morphMs, () => pose.set(rest));
        step.after(morphMs - morphFade, () => {
          pose.update((now) => ({ ...now, fading: true }));
          step.after(morphFade, () => pose.set(rest));
        });
      }));
    }));
  };
  const target = computed(() => ({ identity: props.identity, open: props.open }), { equals: (a, b) => a.identity === b.identity && a.open === b.open });
  changes(target, ({ open }) => {
    if (untracked(animate)) return play(open);
    run();
    step.cancel();
    pose.set(morphStill(open));
  });
  const timing = (): ViewStyle => ({
    transitionDuration: pose().moving ? morphMs : 0,
    transitionTimingFunction: `cubic-bezier(${morphCurve.join(", ")})`,
  });
  const clip = (bottom: number) => `inset(0px 0px ${bottom}px 0px round 20px)`;
  const frameStyle = (): ViewStyle => {
    const { fold } = pose();
    return fold ? { ...timing(), transitionProperty: "clip-path", clipPath: clip(fold.bottom - fold.y) } : {};
  };
  const panelStyle = (): ViewStyle => {
    const { fold } = pose();
    if (!fold) return {};
    return {
      ...timing(),
      transitionProperty: "clip-path, transform",
      transform: [{ translateX: fold.x }, { translateY: fold.y }],
      clipPath: clip(fold.bottom),
    };
  };
  const resting = () => pose().flow === "rest";
  const closing = () => resting() && pose().moving;
  return (
    <View ref={(view) => { box = view; }} class={`relative ${props.class ?? ""}`}>
      <If when={pose().rest}>
        <View class="w-full transition-opacity duration-120 ease-out" disabled={!resting()} accessibilityElementsHidden={!resting()}
          classList={{ "pointer-events-none absolute inset-x-0 top-0 opacity-0": !resting() }}>
          {props.rest((view) => { surface = view; })}
        </View>
      </If>
      <If when={pose().panel}>
        <View class="w-full" disabled={closing()} accessibilityElementsHidden={closing()}
          classList={{
            "pointer-events-none absolute inset-x-0 top-0": resting(),
            "opacity-0": resting() && !pose().moving,
            "opacity-0 transition-opacity duration-100 ease-out": pose().fading,
          }}>
          <View class="w-full" style={frameStyle()}>
            <View ref={(view) => { panel = view; }} class="w-full" style={panelStyle()}>
              {props.children()}
              <If when={pose().fold}>
                <View class={`pointer-events-none absolute inset-0 ${props.tint}`}
                  style={{ ...timing(), transitionProperty: "opacity", opacity: resting() ? 1 : 0 }} />
              </If>
            </View>
          </View>
        </View>
      </If>
    </View>
  );
}

const SETTLE_MS = 300;
const settleCurve: [number, number, number, number] = [0.22, 0.8, 0.2, 1];

export function settlingShift() {
  let running = createAnimatedValue(0);
  let next = createAnimatedValue(0);
  const style = { transform: [{ translateX: Animated.add(running, next) }] };
  const from = (distance: number) => {
    [running, next] = [next, running];
    return running.keyframes([distance, 0], { duration: SETTLE_MS, easing: settleCurve });
  };
  return { from, style };
}

export function animatedValue(value: () => number, identity?: () => unknown, spring: SpringName | (() => SpringName | false) = "smooth"): AnimatedValue {
  let current = untracked(value);
  const node = createAnimatedValue(current);
  const animate = changeGate(identity ?? (() => true), value);
  watch(value, (next) => {
    const go = untracked(animate);
    if (next === current) return;
    current = next;
    const curve = typeof spring === "function" ? spring() : spring;
    if (go && curve) void node.spring(next, springs[curve]);
    else node.set(next);
  });
  return node;
}

export function crossfade<T>(value: () => T, duration = 140): { previous: () => T; progress: AnimatedValue } {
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
  watch(computed(() => active() && motionEnabled()), (run) => {
    if (!run) return;
    void node.keyframes([0, end], { duration, easing: "linear", iterations: "infinite" });
    return () => node.set(0);
  });
  return node;
}

const cycleStarts = new Map<string, number>();

export function playedCycle(key: () => string, { cycle, rest }: { cycle: number; rest: number }): { at: AnimatedValue; playing: () => boolean } {
  const span = cycle - rest;
  const identity = computed(key);
  const enabled = computed(motionEnabled);
  const opens = untracked(enabled);
  const elapsed = Date.now() - (cycleStarts.get(untracked(identity)) ?? 0);
  let joins = opens && elapsed >= 0 && elapsed < cycle ? elapsed : 0;
  const at = createAnimatedValue(Math.min(1, joins / span));
  const playing = signal(opens && joins < span);
  const next = pending();
  watch(() => [identity(), enabled()] as const, ([id, plays]) => {
    if (!plays) return;
    let live = true;
    const play = (from: number) => {
      const start = Date.now() - from;
      cycleStarts.set(id, start);
      const settle = () => {
        playing.set(false);
        next.after(Math.max(0, start + cycle - Date.now()), () => play(0));
      };
      if (from >= span) return settle();
      at.set(from / span);
      playing.set(true);
      void at.timing(1, { duration: span - from, easing: "linear", frameRate: 60 }).then(() => {
        if (live) settle();
      });
    };
    play(joins);
    joins = 0;
    return () => {
      live = false;
      next.cancel();
      playing.set(false);
      at.set(0);
    };
  });
  return { at, playing: () => playing() };
}

const band = 72;
const sweepSpeed = 0.13;
const bandMask = () =>
  `linear-gradient(to right, transparent 0%, ${token("shine-soft")} 15%, ${token("shine-mid")} 35%, ${token("ink")} 50%, ${token("shine-mid")} 65%, ${token("shine-soft")} 85%, transparent 100%)`;

function sweepPhase(width: () => number): AnimatedValue {
  const phase = createAnimatedValue(0);
  watch(computed(() => width() > 0), (measured) => {
    if (!measured) return;
    let running = true;
    const pass = () => {
      phase.set(0);
      const duration = (untracked(width) + band * 2) / sweepSpeed;
      void phase.keyframes([0, 1], { duration, easing: "linear", frameRate: 60 }).then(({ finished }) => {
        if (running && finished) pass();
      });
    };
    pass();
    return () => {
      running = false;
      void phase.stop();
    };
  });
  return phase;
}

function sharedLoop(duration: number, frameRate: number): () => AnimatedValue {
  let node: AnimatedValue | undefined;
  let users = 0;
  return () => {
    const phase = (node ??= createAnimatedValue(0));
    if (users++ === 0) void phase.keyframes([0, 1], { duration, easing: "linear", iterations: "infinite", frameRate });
    cleanup(() => {
      if (--users === 0) void phase.stop();
    });
    return phase;
  };
}

export const haloPhase = sharedLoop(2400, 30);
export const travelPhase = sharedLoop(2600, 30);

function Sweep(props: { class?: string; glow: JSX.Element; children: JSX.Element }) {
  const width = signal(0);
  const phase = sweepPhase(width);
  const offset = computed(() => phase.interpolate({ inputRange: [0, 1], outputRange: [-band, width() + band] }));
  return (
    <View class={props.class}>
      <View class="min-w-0" onLayout={(event) => width.set(event.bounds.size.width)}>
        {props.children}
      </View>
      <View
        accessibilityElementsHidden
        class="pointer-events-none absolute inset-y-0 left-0 overflow-hidden"
        style={{ width: band, maskImage: bandMask(), transform: [{ translateX: offset() }] }}
      >
        <View class="absolute inset-y-0 left-0" style={{ width: width(), transform: [{ translateX: offset().mul(-1) }] }}>
          {props.glow}
        </View>
      </View>
    </View>
  );
}

export function Shimmer(props: { active: boolean; value: string; class?: string; glow: JSX.Element; children: JSX.Element }) {
  return (
    <If when={props.active && motionEnabled()} else={props.children}>
      <Each of={[props.value]} key={(value) => value}>
        {() => <Sweep class={props.class} glow={props.glow}>{props.children}</Sweep>}
      </Each>
    </If>
  );
}

export function PickBorder() {
  const reveal = createAnimatedValue(0);
  if (untracked(motionEnabled)) void reveal.timing(1, { duration: 480, easing: "easeOut" });
  else reveal.set(1);
  return <Canvas testID="browser-pick-border" class="absolute inset-0 z-30 pointer-events-none"
    draw={(cx, { width, height }) => {
      if (width < 24 || height < 24) return;
      const half = width / 2;
      const length = width + height;
      cx.lineWidth = 2;
      cx.strokeStyle = token("pick-edge");
      cx.setLineDash([length, length]);
      cx.lineDashOffset = reveal.interpolate({ inputRange: [0, 1], outputRange: [length, 0] });
      for (const side of [-1, 1]) {
        const x = side === 1 ? width - 1 : 1;
        cx.beginPath();
        cx.moveTo(half, 1);
        cx.lineTo(x - side * 7, 1);
        cx.quadraticCurveTo(x, 1, x, 8);
        cx.lineTo(x, height - 10);
        cx.quadraticCurveTo(x, height - 1, x - side * 9, height - 1);
        cx.lineTo(half, height - 1);
        cx.stroke();
      }
    }}
  />;
}
