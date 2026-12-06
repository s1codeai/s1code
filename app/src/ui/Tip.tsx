import { View } from "nsh";
import { Tooltip as BaseTooltip } from "nsh/base";
import { Kbd } from "./Kbd";
import { Txt } from "./Txt";
import { raised } from "./styles";

export type TipProps = {
  label: string;
  detail?: string;
  shortcut?: string;
  placement?: "top" | "bottom" | "left" | "right";
};

export function Tip(props: TipProps) {
  return (
    <BaseTooltip
      placement={props.placement ?? "bottom"}
      offset={6}
      delay={450}
      class={`flex-row items-center gap-3 rounded-lg ${raised} py-[5px] shadow-md transition-opacity duration-100`}
      classList={{ "pl-[9px] pr-[7px]": props.shortcut !== undefined, "px-[9px]": props.shortcut === undefined, "py-1.5": props.detail !== undefined }}
      startingClass="opacity-0"
      endingClass="opacity-0"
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
