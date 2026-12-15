import { batch, signal, untracked, View } from "nsh";
import { clamp } from "../../lib/collections";
import { pending } from "../../lib/timers";
import { ease, glide } from "../../ui/motion";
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

export function DockLabel(props: { items: DockLabelItem[]; target: string | undefined; open: boolean; center: number | undefined; track: number; scrolled: number; below: boolean; testID: string }) {
  const widths = signal<Record<string, number>>({});
  const index = () => props.items.findIndex((item) => item.id === props.target);
  const width = () => Math.ceil(widths()[props.target ?? ""] ?? 0) + inset;
  const left = () => Math.round(clamp((props.center ?? 0) - width() / 2, -overhang, props.track + overhang - width()));
  const shown = () => props.open && props.center !== undefined && index() >= 0;
  const slide = glide(() => `${left()}/${width()}`, () => `${shown()}/${props.scrolled}`, "brisk");
  return (
    <View
      ref={slide}
      testID={props.testID}
      accessibilityElementsHidden
      importantForAccessibility="no-hide-descendants"
      class={`pointer-events-none absolute h-5 rounded-(--radius-compact) ${hintSurface} transition duration-150`}
      classList={{ "bottom-full mb-0.5": !props.below, "top-full mt-0.5": props.below, "opacity-0": !shown(), "translate-y-1": !shown() && !props.below, "-translate-y-1": !shown() && props.below }}
      style={{ left: left(), width: width() }}
    >
      <Each of={props.items} key={(item) => item.id}>
        {(item, at) => (
          <View
            class={`absolute inset-0 flex-row items-center justify-center transition ${ease.brisk}`}
            classList={{ "opacity-0": item().id !== props.target, "-translate-x-2": at() < index(), "translate-x-2": at() > index() }}
          >
            <View class="max-w-[220px] shrink-0 flex-row items-center gap-1.5" onLayout={({ bounds }) => widths.set({ ...widths(), [item().id]: bounds.size.width })}>
              <Txt size="small" lines={1} shrink>{item().text}</Txt>
              <If when={item().note}>{(note) => <Txt size="small" tone="3" lines={1}>{note()}</Txt>}</If>
            </View>
          </View>
        )}
      </Each>
    </View>
  );
}
