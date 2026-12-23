import { control } from "../../ui/control";
import { horizontalMeasurements } from "../../ui/layout";
import { batch, signal, untracked, View } from "nsh";
import { clamp } from "../../lib/collections";
import { pending } from "../../lib/timers";
import { popupFade } from "../../ui/motion";
import { hintSurface } from "../../ui/styles";
import { Txt } from "../../ui/Txt";

const restDelay = 700;
const leaveGrace = 280;
const overhang = 6;
const inset = 18;

export function dockHover() {
  const target = signal<string | undefined>(undefined);
  const open = signal(false);
  const timer = pending();
  let over: string | undefined;
  const show = (id: string) => {
    timer.cancel();
    batch(() => {
      target.set(id);
      open.set(true);
    });
  };
  const hide = () => {
    timer.cancel();
    open.set(false);
  };
  const release = () => {
    if (untracked(open)) timer.after(leaveGrace, hide);
    else timer.cancel();
  };
  return {
    target: () => target(),
    open: () => open(),
    enter: (id: string) => {
      over = id;
      if (untracked(open)) show(id);
      else timer.after(restDelay, () => show(id));
    },
    leave: (id: string) => {
      if (over !== id) return;
      over = undefined;
      release();
    },
    focus: (id: string) => {
      if (over === undefined) show(id);
    },
    blur: () => {
      if (over === undefined) release();
    },
    press: () => {
      if (over === undefined) hide();
    },
  };
}

export type DockLabelItem = { id: string; text: string; note?: string };

export function DockLabel(props: { items: DockLabelItem[]; target: string | undefined; open: boolean; center: number | undefined; track: number; below: boolean; testID: string }) {
  const widths = horizontalMeasurements();
  const index = () => props.items.findIndex((item) => item.id === props.target);
  const width = () => Math.ceil(widths.get(props.target)?.width ?? 0) + inset;
  const left = () => Math.round(clamp((props.center ?? 0) - width() / 2, -overhang, props.track + overhang - width()));
  const shown = () => props.open && props.center !== undefined && index() >= 0;
  return (
    <View
      testID={props.testID}
      accessibilityElementsHidden
      importantForAccessibility="no-hide-descendants"
      class={`pointer-events-none absolute ${control[20].height} ${control[20].corner} ${hintSurface} ${popupFade}`}
      classList={{ "bottom-full mb-0.5": !props.below, "top-full mt-0.5": props.below, "opacity-0": !shown() }}
      style={{ left: left(), width: width() }}
    >
      <Each of={props.items} key={(item) => item.id}>
        {(item) => (
          <View
            class="absolute inset-0 flex-row items-center justify-center"
            classList={{ "opacity-0": item().id !== props.target }}
          >
            <View class="max-w-55 shrink-0 flex-row items-center gap-1.5" onLayout={({ bounds }) => widths.measure(item().id, bounds)}>
              <Txt size="small" lines={1} shrink>{item().text}</Txt>
              <If when={item().note}>{(note) => <Txt size="small" tone="3" lines={1}>{note()}</Txt>}</If>
            </View>
          </View>
        )}
      </Each>
    </View>
  );
}
