import { context, Scroll, signal, untracked, View, type Bounds, type JSX, type Point, type Signal, type ViewRef } from "nsh";
import { HoverCard as BaseHoverCard } from "nsh/base";
import { latest, watch } from "../lib/reactive";
import { pending } from "../lib/timers";
import { popupFade, popupStart } from "./motion";
import { hoverHeight, hoverMargin, panelWidth, type PanelSize } from "./layout";
import { corner } from "./control";
import { within, withinCorridor } from "./corridor";
import { FreshRow } from "./ControlRow";
import { focusRing, floating, markHover } from "./styles";
import { scrollbarTheme } from "./scrollbar";
import { outerHoverClaim } from "./Tip";

export const HoverPointer = context<Signal<((point: Point) => void) | null> | null>(null);

const opensAfter = 250;
const closesAfter = 160;

export function InteractiveHoverCard(props: {
  label: string;
  size: PanelSize;
  testID?: string;
  cardID?: string;
  trigger: JSX.Element;
  triggerClass?: string;
  placement?: "top" | "left" | "bottom" | "right";
  maxHeight?: number;
  align?: "start" | "end";
  offset?: number;
  hover?: boolean;
  onPointerPress?: () => void;
  children: (close: () => void, first: (button: ViewRef) => void) => JSX.Element;
}) {
  const open = signal(false);
  const keyboard = signal(false);
  const pinned = signal(false);
  const pointer = HoverPointer();
  let anchor: ViewRef | undefined;
  let first: ViewRef | undefined;
  let focusWithin = false;
  let corridor: { trigger: Bounds; card: Bounds } | null = null;
  let position: Point | null = null;
  let exit: Point | null = null;
  const newest = latest();
  const focusFrame = pending();

  function close() {
    focusFrame.cancel();
    newest();
    corridor = null;
    position = null;
    exit = null;
    keyboard.set(false);
    pinned.set(false);
    open.set(false);
    syncOuter();
  }

  function leave(restoreFocus: boolean) {
    close();
    if (restoreFocus) anchor?.focus();
  }

  const visible = () => open() && (keyboard() || pinned() || props.hover !== false);
  const claimOuter = outerHoverClaim();
  const syncOuter = () => claimOuter(untracked(visible));
  const inCorridor = (point: Point) => corridor && withinCorridor(point, exit, corridor.trigger, corridor.card);
  const checkPointer = (point: Point) => {
    position = point;
    if (!corridor) return;
    if (within(corridor.trigger, point)) exit = point;
    else if (!inCorridor(point)) close();
  };
  watch(() => visible() && !keyboard() && !pinned() && pointer, (active) => {
    if (!active) return;
    active.set(checkPointer);
    return () => { if (active() === checkPointer) active.set(null); };
  });

  return (
    <View
      class={props.triggerClass ? "min-w-0 flex-1" : undefined}
      onFocusIn={() => { focusWithin = true; }}
      onFocusOut={() => {
        focusWithin = false;
        if (untracked(keyboard)) close();
      }}
    >
      <BaseHoverCard
        open={visible()}
        openDelay={props.hover === false ? Infinity : opensAfter}
        closeDelay={closesAfter}
        placement={props.placement ?? "top"}
        align={props.align ?? "end"}
        offset={props.offset ?? 5}
        margin={hoverMargin()}
        popupClass={`${corner.card} ${floating} shadow-lg ${popupFade}`}
        popupStyle={{ width: panelWidth(props.size) }}
        popupStartingClass={popupStart()}
        onPosition={pointer ? ({ bounds }) => {
          const fresh = newest();
          void anchor?.measure().then((found) => {
            if (!found || !fresh() || !open()) return;
            corridor = { trigger: { origin: found.pagePosition, size: found.bounds.size }, card: bounds };
            if (position && !pinned() && !keyboard()) checkPointer(position);
          });
        } : undefined}
        onOpenChange={(event) => {
          if (event.open) {
            open.set(true);
            syncOuter();
          } else if (event.reason !== "hover") leave(event.reason === "cancel" && (focusWithin || untracked(keyboard)));
          else if (!untracked(keyboard) && !untracked(pinned) && !(position && inCorridor(position))) close();
        }}
        trigger={
          <View
            ref={(ref) => { anchor = ref; }}
            testID={props.testID}
            accessibilityLabel={props.label}
            role="button"
            accessibilityState={{ expanded: visible(), hasPopup: true }}
            class={`${props.triggerClass ?? `${markHover} p-0.5`} ${focusRing}`}
            onPress={(event) => {
              if (event.clickCount === 0) {
                keyboard.set(true);
                open.set(true);
                syncOuter();
                focusFrame.frame(() => first?.focus());
              } else if (props.onPointerPress) {
                close();
                props.onPointerPress();
              } else if (pinned()) close();
              else {
                pinned.set(true);
                open.set(true);
                syncOuter();
              }
            }}
          >
            {props.trigger}
          </View>
        }
      >
        <Scroll scrollbar={scrollbarTheme} smoothWheel testID={props.cardID} class="min-h-0 min-w-0" style={{ maxHeight: Math.min(hoverHeight(), props.maxHeight ?? Infinity) }}>
          <FreshRow>{props.children(() => leave(untracked(keyboard)), (button) => { first = button; })}</FreshRow>
        </Scroll>
      </BaseHoverCard>
    </View>
  );
}
