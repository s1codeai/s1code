import { type JSX, type ViewRef } from "nsh";
import { Popover as BasePopover } from "nsh/base";
import { popupMargin } from "./layout";
import { floating, InPopover } from "./styles";
import { ease } from "./motion";

const popoverGap = 8;

export type PopoverAnchor = { view: ViewRef | null; top: number | null };

export function popupHeightAbove(anchor: PopoverAnchor | undefined, margin: number): number | undefined {
  return anchor?.top == null ? undefined : Math.max(0, anchor.top - margin - popoverGap - 2);
}

export type PopoverProps = {
  open: boolean;
  trigger?: JSX.Element;
  anchor?: ViewRef | null;
  placement?: "top" | "bottom";
  align?: "start" | "end";
  offset?: number;
  margin?: number;
  children: JSX.Element;
  onOpenChange: (open: boolean) => void;
};

export function Popover(props: PopoverProps) {
  return (
    <BasePopover
      open={props.open}
      onOpenChange={(event) => props.onOpenChange(event.open)}
      placement={props.placement ?? "bottom"}
      align={props.align ?? "start"}
      offset={props.offset ?? popoverGap}
      margin={props.margin ?? popupMargin()}
      trigger={props.trigger}
      anchor={props.anchor}
      popupClass={`overflow-hidden rounded-(--radius-card) ${floating} shadow-lg transition ${ease.snap}`}
      popupStartingClass="opacity-0 scale-[0.97]"
      popupEndingClass="opacity-0 scale-[0.99]"
    >
      <InPopover.Provider value={true}>{props.children}</InPopover.Provider>
    </BasePopover>
  );
}
