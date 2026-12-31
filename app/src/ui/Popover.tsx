import { context, signal, windowSize, type JSX, type ViewRef } from "nsh";
import { Popover as BasePopover } from "nsh/base";
import { latest, watch } from "../lib/reactive";
import { panelWidth, popupMargin, type PanelSize } from "./layout";
import { corner } from "./control";
import { FreshRow } from "./ControlRow";
import { floating, InPopover } from "./styles";
import { popupFade, popupStart } from "./motion";

const popoverGap = 8;
const preferredMinimum = 200;
export const popoverMargin = () => Math.max(12, popupMargin());

export const PopoverAnchor = context<() => ViewRef | null>(() => null);

export type PopoverSide = "top" | "bottom";
export type PopoverFit = { placement: PopoverSide; height: number | undefined };

export function popoverRoom(active: () => boolean) {
  const view = signal<ViewRef | null>(null);
  const room = signal<Record<PopoverSide, number> | null>(null);
  const measure = latest();
  watch(() => [view(), windowSize(), active()] as const, ([target, size]) => {
    const fresh = measure();
    void target?.measure().then((found) => {
      if (!fresh() || !found) return;
      const top = found.pagePosition.y;
      room.set({ top, bottom: size.height - top - found.bounds.size.height });
    });
  });
  const fit = (preferred: PopoverSide): PopoverFit => {
    const sides = room();
    if (!sides) return { placement: preferred, height: undefined };
    const other: PopoverSide = preferred === "top" ? "bottom" : "top";
    const placement = sides[preferred] >= preferredMinimum || sides[preferred] >= sides[other] ? preferred : other;
    return { placement, height: Math.max(0, sides[placement] - popoverMargin() - popoverGap - 2) };
  };
  return { ref: (target: ViewRef) => view.set(target), fit };
}

export type PopoverProps = {
  open: boolean;
  trigger?: JSX.Element;
  anchor?: ViewRef | null;
  placement?: PopoverSide;
  align?: "start" | "end";
  offset?: number;
  margin?: number;
  picker?: boolean;
  size?: PanelSize;
  children: JSX.Element;
  onOpenChange: (open: boolean) => void;
  onClose?: () => void;
};

export function Popover(props: PopoverProps) {
  return (
    <BasePopover
      open={props.open}
      onOpenChange={(event) => props.onOpenChange(event.open)}
      onClose={props.onClose}
      placement={props.placement ?? "bottom"}
      align={props.align ?? "start"}
      offset={props.offset ?? popoverGap}
      margin={props.margin ?? popupMargin()}
      trigger={props.trigger}
      anchor={props.anchor}
      popupClass={`overflow-hidden ${props.picker ? corner.dock : corner.card} ${floating} shadow-lg ${popupFade}`}
      popupStyle={props.size ? { width: panelWidth(props.size) } : undefined}
      popupStartingClass={popupStart()}
    >
      <InPopover.Provider value={true}><FreshRow>{props.children}</FreshRow></InPopover.Provider>
    </BasePopover>
  );
}

export type PassivePopoverProps = {
  anchor: ViewRef;
  onPosition: () => void;
  onEscape: () => void;
  onClose: () => void;
  children: JSX.Element;
};

export function PassivePopover(props: PassivePopoverProps) {
  const open = signal(true);
  return (
    <BasePopover open={open()} anchor={props.anchor} placement="top" align="start" offset={6} margin={8} closeOnPressOutside={false}
      onPosition={props.onPosition} onCancel={() => open.set(false)} onOpenChange={props.onEscape} onClose={props.onClose}>
      {props.children}
    </BasePopover>
  );
}
