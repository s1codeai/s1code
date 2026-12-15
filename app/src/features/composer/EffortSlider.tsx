import { computed, signal, View, type GestureResponderEvent, type KeyEvent, type ViewRef } from "nsh";
import { clamp } from "../../lib/collections";
import { Material } from "../../ui/Material";
import { animatedValue, ease } from "../../ui/motion";
import { focusRing } from "../../ui/styles";
import type { EffortStop } from "./effort";

const knob = 28;
const inset = 12;
const detent = 5;

const moves = new Map<string, number>([
  ["ArrowRight", 1],
  ["ArrowUp", 1],
  ["ArrowLeft", -1],
  ["ArrowDown", -1],
  ["PageUp", Infinity],
  ["PageDown", -Infinity],
  ["Home", -Infinity],
  ["End", Infinity],
]);
const sliderKeys = [...moves.keys()];

export type EffortSliderProps = {
  kind?: string;
  stops: EffortStop[];
  level: string;
  full: boolean;
  energy: number;
  speed: number;
  disabled: boolean;
  label: string;
  valueText: string;
  description: string;
  onPreview: (level: string) => void;
  onCommit: (level: string) => void;
};

export function EffortSlider(props: EffortSliderProps) {
  const width = signal(0);
  const held = signal<number | null>(null);
  let view: ViewRef | undefined;
  let aimed: string | undefined;
  const last = () => props.stops.length - 1;
  const fixed = () => last() < 0;
  const active = () => !fixed() && !props.disabled;
  const index = computed(() => props.stops.findIndex((stop) => stop.id === props.level));
  const unset = () => !props.full && !fixed() && index() < 0;
  const spot = (at: number) => last() < 1 ? width() - inset : inset + ((width() - 2 * inset) * at) / last();
  const rest = () => {
    if (props.full || fixed()) return width() - inset;
    return unset() ? width() / 2 : spot(index());
  };
  const place = animatedValue(() => held() ?? rest(), () => width(), () => held() === null ? "lively" : "snap");
  const passed = (at: number) => !unset() && (props.full || fixed() || at <= index());
  const solid = () => {
    if (fixed()) return 0.55;
    return unset() ? 0 : 1;
  };
  const follow = (event: GestureResponderEvent) => {
    const at = clamp(event.locationX, inset, width() - inset);
    const near = last() < 1 ? 0 : Math.round(((at - inset) / (width() - 2 * inset)) * last());
    const stop = props.stops[near];
    if (!stop) return;
    const off = at - spot(near);
    held.set(spot(near) + Math.sign(off) * Math.max(0, Math.abs(off) - detent));
    if (stop.id === aimed) return;
    aimed = stop.id;
    props.onPreview(stop.id);
  };
  const release = () => {
    const level = aimed;
    aimed = undefined;
    if (level !== undefined) props.onCommit(level);
    held.set(null);
  };
  const step = (by: number) => {
    if (props.full && by > 0) return;
    const from = props.full ? last() + 1 : index();
    const next = from < 0 && Number.isFinite(by) ? Math.floor((last() + 1) / 2) : clamp(from + by, 0, last());
    const stop = props.stops[next];
    if (stop && (stop.id !== props.level || props.full)) props.onCommit(stop.id);
  };
  const press = (event: KeyEvent) => {
    if (event.modifiers.platform || event.modifiers.control || event.modifiers.alt) return;
    const by = moves.get(event.key);
    if (by && active()) step(by);
  };
  return (
    <View
      ref={(ref) => { view = ref; }}
      testID="picker-effort"
      class={`relative h-7 min-w-0 flex-1 justify-center rounded-full ${focusRing}`}
      classList={{ "cursor-grab": active() && held() === null, "cursor-grabbing": held() !== null, "opacity-40": props.disabled }}
      focusable={active()}
      captureKeys={active() ? sliderKeys : "none"}
      onKeyDown={press}
      role="adjustable"
      accessibilityLabel={props.label}
      accessibilityDescription={props.description || undefined}
      accessibilityValue={{ min: 0, max: Math.max(last(), 0), now: props.full ? last() : Math.max(index(), 0), text: props.valueText }}
      accessibilityState={{ disabled: !active() }}
      accessibilityActions={active() ? [{ name: "increment" }, { name: "decrement" }] : undefined}
      onAccessibilityAction={({ actionName }) => step(actionName === "increment" ? 1 : -1)}
      onLayout={({ bounds }) => width.set(bounds.size.width)}
      onStartShouldSetResponder={active}
      onResponderGrant={(event) => {
        view?.focus();
        follow(event);
        return true;
      }}
      onResponderTerminationRequest={() => false}
      onResponderMove={follow}
      onResponderRelease={release}
      onResponderTerminate={release}
    >
      <Material
        class="absolute inset-x-0 top-0.5 h-6 rounded-full"
        kind={props.kind}
        energy={props.energy}
        speed={props.speed}
        fill={place.add(inset)}
        ghost={unset() ? 0.5 : 0.14}
        solid={solid()}
        slim={fixed()}
      />
      <Each of={props.stops} key={(stop) => stop.id}>
        {(stop, at) => (
          <View testID={`effort-${stop().id}`} class="pointer-events-none absolute top-3 size-1 items-center justify-center" style={{ left: spot(at()) - 2 }}>
            <View class="size-[3px] rounded-full bg-fg-4 transition-opacity duration-150" classList={{ "opacity-0": passed(at()) }} />
          </View>
        )}
      </Each>
      <View class="pointer-events-none absolute left-0 top-0 size-7 transition-opacity duration-150" classList={{ "opacity-0": fixed() || width() === 0 }}
        style={{ transform: [{ translateX: place.sub(knob / 2) }] }}>
        <View class={`size-7 rounded-full transition-all ${ease.snap}`} classList={{
          "border-2 border-fg-3": unset(),
          "border border-line-2 bg-knob shadow-md": !unset(),
          "scale-[1.06]": held() !== null,
        }} />
      </View>
    </View>
  );
}
