import { type JSX } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { fieldFocus, focusRing, pressScale } from "./styles";
import { Txt } from "./Txt";

export function PickField(props: { icon?: IconName; leading?: JSX.Element; text: string | null; placeholder: string; tags?: string[]; testID: string; onPress: () => void }) {
  return (
    <BaseButton testID={props.testID} accessibilityLabel={props.text ?? props.placeholder} onPress={props.onPress}
      class={`h-7 min-w-0 flex-1 flex-row items-center gap-2 rounded-(--radius-row) border border-line-2 bg-raised px-[9px] hover:bg-surface-2 ${fieldFocus} ${focusRing} ${pressScale}`}>
      <If when={props.leading} else={<If when={props.icon}>{(name) => <Icon name={name()} size={14} tone="3" />}</If>}>
        {(leading) => leading()}
      </If>
      <Txt tone={props.text ? "1" : "4"} lines={1} middle grow>{props.text ?? props.placeholder}</Txt>
      <Each of={props.tags ?? []} key={(tag) => tag}>
        {(tag) => <Txt size="small" tone="3">{tag()}</Txt>}
      </Each>
      <Icon name="chevron-right" size={14} tone="4" />
    </BaseButton>
  );
}
