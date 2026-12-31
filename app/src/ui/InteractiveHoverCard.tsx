import { context, Scroll, signal, untracked, View, type Bounds, type JSX, type Point, type Signal, type ViewRef } from "nsh";
import { HoverCard as BaseHoverCard } from "nsh/base";
import { latest, watch } from "../lib/reactive";
import { pending } from "../lib/timers";
import { popupFade, popupStart } from "./motion";
import { hoverHeight, hoverMargin, panelWidth, type PanelSize } from "./layout";
import { corner } from "./control";
import { FreshRow } from "./ControlRow";
import { focusRing, floating, markHover } from "./styles";
import { scrollbarTheme } from "./scrollbar";
import { outerHoverClaim } from "./Tip";

export const HoverPointer = context<Signal<((point: Point) => void) | null> | null>(null);

type Span = { y: number; left: number; right: number };

function contains(box: Bounds, point: Point): boolean {
  return point.x >= box.origin.x && point.x <= box.origin.x + box.size.width
    && point.y >= box.origin.y && point.y <= box.origin.y + box.size.height;
}

function between(point: Point, from: Span, to: Span): boolean {
  const progress = (point.y - from.y) / (to.y - from.y || 1);
  if (progress < 0 || progress > 1) return false;
  return point.x >= from.left + progress * (to.left - from.left) && point.x <= from.right + progress * (to.right - from.right);
}

function withinCorridor(point: Point, exit: Point | null, trigger: Bounds, card: Bounds): boolean {
  if (contains(trigger, point) || contains(card, point)) return true;
  const above = card.origin.y < trigger.origin.y;
  const edge = { y: above ? card.origin.y + card.size.height : card.origin.y, left: card.origin.x, right: card.origin.x + card.size.width };
  const near = { y: above ? trigger.origin.y : trigger.origin.y + trigger.size.height, left: trigger.origin.x, right: trigger.origin.x + trigger.size.width };
  const apex = exit ?? { x: trigger.origin.x + trigger.size.width / 2, y: trigger.origin.y + trigger.size.height / 2 };
  return between(point, near, edge) || between(point, { y: apex.y, left: apex.x, right: apex.x }, edge);
}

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
  hoverCorridor?: boolean;
  onPointerPress?: () => void;
  delay?: number;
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
  const track = () => props.hoverCorridor && pointer;
  const inCorridor = (point: Point) => corridor && withinCorridor(point, exit, corridor.trigger, corridor.card);
  const checkPointer = (point: Point) => {
    position = point;
    if (!corridor) return;
    if (contains(corridor.trigger, point)) exit = point;
    else if (!inCorridor(point)) close();
  };
  watch(() => visible() && !keyboard() && !pinned() && track(), (active) => {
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
        openDelay={props.hover === false ? Infinity : props.delay ?? 0}
        closeDelay={160}
        placement={props.placement ?? "top"}
        align={props.align ?? "end"}
        offset={props.offset ?? 5}
        margin={hoverMargin()}
        popupClass={`${corner.card} ${floating} shadow-lg ${popupFade}`}
        popupStyle={{ width: panelWidth(props.size) }}
        popupStartingClass={popupStart()}
        onPosition={track() ? ({ bounds }) => {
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
              } else if (props.hoverCorridor) {
                if (pinned()) close();
                else {
                  pinned.set(true);
                  open.set(true);
                  syncOuter();
                }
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
