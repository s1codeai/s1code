import { computed, PanResponder, signal, untracked, View, type JSX, type KeyEvent, type TouchProps, type ViewRef, type ViewStyle } from "nsh";
import { t } from "nsh/i18n";
import { clamp } from "../lib/collections";
import { watch } from "../lib/reactive";
import { dragRange, dropPlace, moved, offsetAt, pendingOrder } from "../lib/reorder";
import { nextFrame, pending } from "../lib/timers";
import { control, corner } from "./control";
import { FailureMark, failureSlot, pressing, type FailureSlot } from "./failure";
import { isNarrow } from "./layout";
import { glide, motionEnabled } from "./motion";
import { focusRing, rowGroup, rowHover, stopDot } from "./styles";
import { Tip } from "./Tip";

const slideMs = 160;
const threshold = 4;
const steps = new Map<string, number>([["ArrowUp", -1], ["ArrowDown", 1]]);
const stepKeys = [...steps.keys()];

type Held = { key: string; keys: readonly string[]; from: number; sizes: number[]; by: number; landing: number | null };

const placeOf = (held: Held) => held.landing ?? dropPlace(held.sizes, held.from, held.by);

function Dots() {
  return (
    <View class="pointer-events-none size-4 flex-row gap-[3px] pl-[3px]">
      <Each of={[0, 1]}>
        {() => (
          <View class="gap-[3px]">
            <Each of={[0, 1, 2]}>{() => <View class={`${stopDot} group-hover:bg-fg-3`} />}</Each>
          </View>
        )}
      </Each>
    </View>
  );
}

function Grip(props: {
  name: string;
  place: number;
  count: number;
  held: boolean;
  hint: string;
  failure: FailureSlot;
  pan: TouchProps;
  testID: string;
  gripRef: (view: ViewRef) => void;
  step: (by: number) => void;
}) {
  const press = (event: KeyEvent) => {
    if (event.modifiers.platform || event.modifiers.control || event.modifiers.alt) return;
    const by = steps.get(event.key);
    if (by) props.step(by);
  };
  return (
    <If when={!props.failure.text()} else={
      <View class={`shrink-0 items-center justify-center ${control[28].square}`}><FailureMark slot={props.failure} testID={`${props.testID}-failed`} /></View>
    }>
      <View
        {...props.pan}
        ref={props.gripRef}
        testID={props.testID}
        hitSlop={isNarrow() ? { top: 8, right: 8, bottom: 8 } : 0}
        focusable
        captureKeys={stepKeys}
        onKeyDown={press}
        role="adjustable"
        accessibilityLabel={t("list.order", { name: props.name })}
        accessibilityDescription={props.hint}
        accessibilityValue={{ min: 1, max: props.count, now: props.count - props.place, text: t("list.place", { place: props.place + 1, count: props.count }) }}
        accessibilityActions={[{ name: "increment" }, { name: "decrement" }]}
        onAccessibilityAction={({ actionName }) => props.step(actionName === "increment" ? -1 : 1)}
        tooltip={<Tip label={t("list.drag")} suppressed={props.held} placement="top" />}
        class={`shrink-0 items-center justify-center ${control[28].square} ${corner.row} ${focusRing}`}
        classList={{ "cursor-grab": !props.held, "cursor-grabbing": props.held }}
      >
        <Dots />
      </View>
    </If>
  );
}

export function Sortable<T>(props: {
  items: T[];
  keyOf: (item: T) => string;
  nameOf: (item: T) => string;
  fixed: (item: T) => boolean;
  hint: string;
  testID: string;
  onOrder: (keys: string[]) => Promise<void>;
  children: (item: () => T, grip: () => JSX.Element) => JSX.Element;
}) {
  const held = signal<Held | null>(null);
  const chosen = signal<string[] | null>(null);
  const landing = pending();
  const sizes = new Map<string, number>();
  const grips = new Map<string, ViewRef>();
  const saved = computed(() => props.items.map(props.keyOf), { equals: (a, b) => a.join("\n") === b.join("\n") });
  const resting = computed((): readonly string[] => pendingOrder(chosen(), saved()) ?? saved());
  const order = computed((): readonly string[] => held()?.keys ?? resting());
  const items = computed(() => {
    const byKey = new Map(props.items.map((item) => [props.keyOf(item), item]));
    return order().flatMap((key) => byKey.get(key) ?? []);
  });
  const sortable = () => props.items.filter((item) => !props.fixed(item)).length > 1;
  const settle = () => {
    landing.cancel();
    held.set(null);
  };
  watch(saved, () => {
    const now = untracked(held);
    if (now && now.keys.join("\n") !== untracked(saved).join("\n") && !pendingOrder([...now.keys], untracked(saved))) settle();
  });
  const save = (failure: FailureSlot, next: string[]) => {
    chosen.set(next);
    pressing(failure, () => {
      void props.onOrder(next).finally(() => nextFrame(() => { if (untracked(chosen) === next) chosen.set(null); }));
    });
  };
  const lift = (key: string) => {
    settle();
    const keys = untracked(order);
    held.set({ key, keys, from: keys.indexOf(key), sizes: keys.map((entry) => sizes.get(entry) ?? 0), by: 0, landing: null });
  };
  const follow = (by: number) => {
    const now = untracked(held);
    if (!now || now.landing !== null) return;
    const { min, max } = dragRange(now.sizes, now.from);
    held.set({ ...now, by: clamp(by, min, max) });
  };
  const drop = (failure: FailureSlot) => {
    const now = untracked(held);
    if (!now || now.landing !== null) return;
    const to = placeOf(now);
    held.set({ ...now, landing: to });
    if (to !== now.from) save(failure, moved(now.keys, now.from, to));
    if (motionEnabled()) landing.after(slideMs, settle);
    else settle();
  };
  const drag = (key: () => string, failure: FailureSlot, whole: boolean) => PanResponder.create({
    onStartShouldSetPanResponder: () => !whole && sortable(),
    onMoveShouldSetPanResponder: (event, { dy }) => whole && sortable() && event.pointerType === "mouse" && Math.abs(dy) > threshold,
    onPanResponderGrant: () => lift(key()),
    onPanResponderMove: (_, { dy }) => follow(dy),
    onPanResponderRelease: () => drop(failure),
    onPanResponderTerminate: settle,
    onPanResponderTerminationRequest: () => false,
  }).panHandlers;
  const step = (key: string, failure: FailureSlot, by: number) => {
    settle();
    const keys = untracked(order);
    const from = keys.indexOf(key);
    if (from + by < 0 || from + by >= keys.length) return;
    save(failure, moved(keys, from, from + by));
    nextFrame(() => grips.get(key)?.focus());
  };
  const pose = (key: string): ViewStyle => {
    const now = held();
    if (!now) return {};
    const own = now.key === key;
    const following = own && now.landing === null;
    return {
      transform: [{ translateY: following ? now.by : offsetAt(now.sizes, now.from, placeOf(now), now.keys.indexOf(key)) }],
      transitionProperty: "transform, box-shadow",
      transitionDuration: following || !motionEnabled() ? 0 : slideMs,
      transitionTimingFunction: "cubic-bezier(0.2, 0, 0, 1)",
    };
  };
  return (
    <View testID={props.testID}>
      <Each of={items()} key={props.keyOf}>
        {(item, index) => {
          const key = () => props.keyOf(item());
          const id = untracked(key);
          const failure = failureSlot();
          const flow = glide(() => resting().join("\n"), undefined, () => untracked(held) ? false : slideMs);
          const lifted = () => held()?.key === id && held()?.landing === null;
          const movable = () => sortable() && !props.fixed(item());
          const grip = () => (
            <If when={movable()}>
              <Grip name={props.nameOf(item())} place={index()} count={props.items.length} held={lifted()} hint={props.hint} failure={failure}
                pan={drag(key, failure, false)} testID={`${props.testID}-grip-${id}`} gripRef={(view) => grips.set(id, view)} step={(by) => step(id, failure, by)} />
            </If>
          );
          return (
            <View
              {...drag(key, failure, true)}
              ref={flow}
              class={`relative ${rowGroup}`}
              classList={{ [rowHover]: !held(), "z-10": held()?.key === id, "bg-raised shadow-md": lifted() }}
              style={pose(id)}
              onLayout={({ bounds }) => sizes.set(id, bounds.size.height)}
            >
              {props.children(item, grip)}
            </View>
          );
        }}
      </Each>
    </View>
  );
}
