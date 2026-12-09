import { View } from "nsh";
import { Tooltip as BaseTooltip } from "nsh/base";
import { Kbd } from "./Kbd";
import { Txt } from "./Txt";
import { floating } from "./styles";

export type TipProps = {
  label: string;
  detail?: string;
  detailRow?: boolean;
  shortcut?: string;
  placement?: "top" | "bottom" | "left" | "right";
};

export function Tip(props: TipProps) {
  return (
    <BaseTooltip
      placement={props.placement ?? "bottom"}
      offset={6}
      delay={props.detailRow ? 600 : 450}
      class={props.detailRow
        ? `flex-row items-center gap-3 rounded-md ${floating} px-2 py-1 shadow-md transition-all duration-100`
        : `flex-row items-center gap-3 rounded-lg ${floating} py-[5px] shadow-md transition-opacity duration-100`}
      classList={{ "pl-[9px] pr-[7px]": props.shortcut !== undefined, "px-[9px]": props.shortcut === undefined && !props.detailRow, "py-1.5": props.detail !== undefined }}
      startingClass={props.detailRow ? "opacity-0 scale-[0.98]" : "opacity-0"}
      endingClass={props.detailRow ? "opacity-0 scale-[0.98]" : "opacity-0"}
    >
      <View class="gap-0.5">
        <Txt>{props.label}</Txt>
        <If when={props.detail}>
          {(detail) => (
            <Txt size="small" tone="3" tabular>
              {detail()}
            </Txt>
          )}
        </If>
      </View>
      <If when={props.shortcut}>{(keys) => <Kbd keys={keys()} />}</If>
    </BaseTooltip>
  );
}
