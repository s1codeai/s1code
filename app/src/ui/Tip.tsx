import { keymap } from "nsh";
import { Tooltip as BaseTooltip } from "nsh/base";
import { Txt } from "./Txt";

export type TipProps = {
  label: string;
  shortcut?: string;
  placement?: "top" | "bottom" | "left" | "right";
};

export function Tip(props: TipProps) {
  return (
    <BaseTooltip
      placement={props.placement ?? "bottom"}
      offset={6}
      delay={450}
      class="flex-row items-center gap-2 rounded-lg border border-line-1 bg-raised px-2 py-1 shadow-md transition-opacity duration-100"
      startingClass="opacity-0"
      endingClass="opacity-0"
    >
      <Txt size="small">{props.label}</Txt>
      <If when={props.shortcut}>
        {(keys) => (
          <Txt size="small" tone="3">
            {keymap.label(keys())}
          </Txt>
        )}
      </If>
    </BaseTooltip>
  );
}
