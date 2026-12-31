import { computed, Scroll, untracked, View, type JSX, type KeyEvent } from "nsh";
import { watch } from "../lib/reactive";
import { moved } from "../lib/reorder";
import { corner } from "./control";
import { glide, moving } from "./motion";
import { FADE, scrollStrip } from "./scrollEdges";
import { dragOrder } from "./Sortable";

const gap = 2;
const narrowest = 100;
const widest = 200;
const steps = new Map<string, number>([["ArrowLeft", -1], ["ArrowRight", 1]]);
const stepKeys = ["shift+ArrowLeft", "shift+ArrowRight"];

const across = (count: number, width: number) => count * width + Math.max(0, count - 1) * gap;

export function SortableTabs<T>(props: {
  items: T[];
  keyOf: (item: T) => string;
  active: string | null;
  identity: unknown;
  testID: string;
  onOrder: (keys: string[]) => void;
  children: (item: () => T, dragging: () => boolean) => JSX.Element;
}) {
  const strip = scrollStrip(FADE);
  const resting = computed((): readonly string[] => props.items.map(props.keyOf), { equals: (a, b) => a.join("\n") === b.join("\n") });
  const count = () => resting().length;
  const pitch = () => (strip.size() + strip.limit() + gap) / Math.max(1, count());
  const drag = dragOrder({ axis: "horizontal", resting, sizeOf: () => untracked(pitch), scrolled: strip.offset });
  const items = computed(() => {
    const byKey = new Map(props.items.map((item) => [props.keyOf(item), item]));
    return drag.order().flatMap((key) => byKey.get(key) ?? []);
  });
  const show = (key: string, by: number, animated: boolean, margin?: number) => untracked(() => {
    const index = drag.order().indexOf(key);
    if (index >= 0 && strip.size()) strip.bring({ x: index * pitch() + by, width: pitch() - gap }, animated, margin);
  });
  watch(computed(() => `${props.active}/${count()}/${strip.size()}/${strip.limit()}`), () => {
    const active = untracked(() => props.active);
    if (active && !untracked(drag.held)) show(active, 0, untracked(moving));
  });
  const step = (key: string, event: KeyEvent) => {
    const by = steps.get(event.key);
    if (!by || !event.modifiers.shift || event.modifiers.platform || event.modifiers.control || event.modifiers.alt) return;
    drag.settle();
    const keys = untracked(resting);
    const to = keys.indexOf(key) + by;
    if (to >= 0 && to < keys.length) props.onOrder(moved(keys, to - by, to));
  };
  return (
    <Scroll horizontal ref={strip.ref} testID={props.testID} scrollbar={false} class="h-full min-w-0 flex-1" style={{ maxWidth: across(count(), widest) }}
      fadingEdgeLength={strip.fade()} onLayout={strip.view} onScroll={strip.scroll}>
      <View class="h-full min-w-full shrink-0 flex-row items-center" style={{ gap, width: across(count(), narrowest) }} onLayout={strip.content}>
        <Each of={items()} key={props.keyOf}>
          {(item) => {
            const id = untracked(() => props.keyOf(item()));
            const flow = glide(() => resting().join("\n"), () => props.identity, drag.slide);
            const held = () => drag.held() === id;
            const pan = drag.pan(() => id, { press: () => false, move: () => untracked(count) > 1 }, props.onOrder, () => show(id, untracked(drag.travelled), false, 0));
            return (
              <View {...pan} ref={flow} class="relative min-w-0 flex-1 basis-0" classList={{ "z-10": held() }} captureKeys={stepKeys} onKeyDown={(event) => step(id, event)}>
                <If when={held()}>
                  <View class={`absolute inset-0 bg-surface-1 ${corner.row}`} style={{ transform: [{ translateX: drag.slot(id) }] }} />
                </If>
                <View class={corner.row} classList={{ "bg-raised": held() }} style={drag.pose(id)}>
                  {props.children(item, held)}
                  <If when={held()}><View class={`pointer-events-none absolute inset-0 border border-line-2 ${corner.row}`} /></If>
                </View>
              </View>
            );
          }}
        </Each>
      </View>
    </Scroll>
  );
}
