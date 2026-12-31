import { horizontalMeasurements } from "../../ui/layout";
import { computed, PanResponder, signal, View, type KeyEvent, type ViewRef, type WheelEvent } from "nsh";
import { AgentLogo } from "../../ui/AgentLogo";
import { animatedValue } from "../../ui/motion";
import { Pressable } from "../../ui/Pressable";
import { focusRing, reelFrame } from "../../ui/styles";
import { Txt } from "../../ui/Txt";

const notch = 26;
const lock = 110;
const stride = 46;
const edge = "linear-gradient(to right, transparent 2%, black 30%, black 70%, transparent 98%)";

export type ReelItem = { id: string; label: string; kind?: string; testID: string };

export type ModelReelProps = {
  label: string;
  tab: string;
  items: ReelItem[];
  selected: string | undefined;
  reelRef?: (view: ViewRef) => void;
  onType: (text: string) => void;
  onPick: (id: string) => void;
  onStep: (by: number) => void;
};

export function ModelReel(props: ModelReelProps) {
  const width = signal(0);
  const pull = signal(0);
  const spots = horizontalMeasurements();
  const key = (id: string) => `${props.tab}\n${id}`;
  const centre = computed(() => {
    const id = props.selected ?? props.items[0]?.id;
    return id === undefined ? undefined : spots.get(key(id));
  });
  const dragging = signal(false);
  let shown = 0;
  const target = computed(() => {
    const found = centre();
    if (found && width()) shown = width() / 2 - found.x - found.width / 2;
    return shown + pull();
  });
  const offset = animatedValue(target, () => `${props.tab}\n${width()}\n${centre() !== undefined}`, () => dragging() ? false : "snap");
  let turned = 0;
  let until = 0;
  const wheel = (event: WheelEvent) => {
    const now = performance.now();
    if (now < until) return;
    const { x, y } = event.delta;
    turned += (Math.abs(x) > Math.abs(y) ? x : y) * (event.deltaMode === "lines" ? 16 : 1);
    if (Math.abs(turned) < notch) return;
    props.onStep(Math.sign(turned));
    turned = 0;
    until = now + lock;
  };
  let moved = 0;
  const settle = () => {
    dragging.set(false);
    pull.set(0);
  };
  const drag = PanResponder.create({
    onMoveShouldSetPanResponder: (_, gesture) => Math.abs(gesture.dx) > 6 && Math.abs(gesture.dx) > Math.abs(gesture.dy),
    onPanResponderGrant: () => {
      dragging.set(true);
      moved = 0;
    },
    onPanResponderMove: (_, gesture) => {
      const steps = Math.trunc((gesture.dx - moved) / stride);
      if (steps) {
        moved += steps * stride;
        props.onStep(-steps);
      }
      pull.set(gesture.dx - moved);
    },
    onPanResponderRelease: settle,
    onPanResponderTerminate: settle,
  });
  const press = (event: KeyEvent) => {
    if (event.modifiers.platform || event.modifiers.control || event.modifiers.alt) return;
    if (event.key === "ArrowLeft") props.onStep(-1);
    if (event.key === "ArrowRight") props.onStep(1);
  };
  return (
    <View
      {...drag.panHandlers}
      ref={props.reelRef}
      testID="picker-reel"
      class={`${reelFrame} ${focusRing}`}
      focusable
      captureKeys={["ArrowLeft", "ArrowRight"]}
      onKeyDown={press}
      onTextInput={({ text }) => props.onType(text)}
      onWheel={wheel}
      role="group"
      accessibilityLabel={props.label}
    >
      <View class="relative h-full overflow-hidden" style={{ maskImage: edge }} onLayout={({ bounds }) => width.set(bounds.size.width)}>
        <View class="absolute inset-y-0 left-0">
          <View class="h-full flex-row" style={{ transform: [{ translateX: offset }] }}>
            <Each of={props.items} key={(item) => key(item.id)}>
              {(item) => {
                const on = () => item().id === props.selected;
                const id = key(item().id);
                return (
                  <View class="h-full shrink-0" onLayout={({ bounds }) => spots.measure(id, bounds)}>
                    <Pressable testID={item().testID} label={item().label} shape="reel" selected={on()} focusable={false} onPress={() => props.onPick(item().id)}>
                      <If when={item().kind}>{(kind) => <AgentLogo kind={kind()} size={16} />}</If>
                      <Txt size="level" tone={on() ? "1" : "4"} hoverTone="2" weight={on() ? "semibold" : "normal"}>{item().label}</Txt>
                    </Pressable>
                  </View>
                );
              }}
            </Each>
          </View>
        </View>
      </View>
    </View>
  );
}
