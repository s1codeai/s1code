import { batch, computed, createMotion, LayoutAnimation, reduceMotion, signal, untracked, View, type JSX, type MotionSpec } from "nsh";
import { Collapsible } from "nsh/base";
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

export function settleOn(source: () => unknown, ms?: number): void {
  watch(source, () => settle(ms));
}

const unset = Symbol("unset");

function changeGate(identity: () => unknown, change: () => unknown): () => boolean {
  let previous: unknown = unset;
  return computed(() => {
    change();
    const current = identity();
    const same = previous === current;
    previous = current;
    return same && moving();
  });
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

export function Reveal(props: { open: boolean; animate?: boolean; content: JSX.Element; children?: JSX.Element; class?: string }) {
  let opened = false;
  const ever = computed(() => (opened = opened || props.open));
  return (
    <Collapsible
      revealSpring={revealSpring(props.open, props.animate === true && moving())}
      reveal
      open={props.open}
      class={props.class}
      content={<If when={ever()}>{props.content}</If>}
    >
      {props.children}
    </Collapsible>
  );
}

export function Chevron(props: { open: boolean; tone?: Tone; hoverTone?: "1" | "2"; small?: boolean; testID?: string }) {
  return (
    <View testID={props.testID} class={`shrink-0 items-center justify-center transition-transform ${ease.snap}`} classList={{ "rotate-90": props.open }}>
      <If when={props.small} else={<Icon name="chevron-right" size={14} tone={props.tone ?? "3"} hoverTone={props.hoverTone} />}>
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

export type SwapKind = "pop" | "fade" | "rise" | "drop";

const swaps: Record<SwapKind, MotionSpec> = {
  pop: { duration: 280, easing: "easeOut", keyframes: { opacity: [0, 1, 1], scale: [0.55, 1.08, 1] } },
  fade: { duration: 180, easing: "easeOut", keyframes: { opacity: [0, 1] } },
  rise: { duration: 220, easing: [0.2, 0.8, 0.2, 1], keyframes: { opacity: [0, 1], translateY: [6, 0] } },
  drop: { duration: 220, easing: [0.2, 0.8, 0.2, 1], keyframes: { opacity: [0, 1], translateY: [-6, 0] } },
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

const arrive: MotionSpec = { duration: 260, easing: [0.2, 0.8, 0.2, 1], keyframes: { opacity: [0, 1], translateY: [-4, 0] } };

export function arrival(arriving: boolean | undefined): MotionSpec | undefined {
  return arriving && untracked(moving) ? arrive : undefined;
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
  watch(open, (visible) => {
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

export function layoutNext(spring: SpringName = "smooth"): void {
  if (!untracked(moving)) return;
  LayoutAnimation.configureNext({
    duration: 320,
    update: { type: "spring", ...springs[spring] },
    create: { type: "easeOut", property: "opacity", duration: 200, delay: 40 },
    delete: { type: "easeIn", property: "opacity", duration: 110 },
  });
}
