import { type JSX } from "nsh";
import { Popover as BasePopover } from "nsh/base";

export type PopoverProps = {
  open: boolean;
  trigger: JSX.Element;
  placement?: "top" | "bottom";
  align?: "start" | "end";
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
      offset={8}
      trigger={props.trigger}
      popupClass="overflow-hidden rounded-(--radius-menu) border border-line-1 bg-raised shadow-lg transition-all duration-100"
      popupStartingClass="opacity-0 translate-y-1"
      popupEndingClass="opacity-0"
    >
      {props.children}
    </BasePopover>
  );
}
