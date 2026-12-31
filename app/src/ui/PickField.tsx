import { type JSX } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { control } from "./control";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { fieldFrame, focusRing, pressScale } from "./styles";
import { Txt } from "./Txt";

export function PickField(props: { icon?: IconName; leading?: JSX.Element; text: string | null; placeholder: string; tags?: string[]; testID: string; onPress: () => void }) {
  return (
    <BaseButton testID={props.testID} accessibilityLabel={props.text ?? props.placeholder} onPress={props.onPress}
      class={`min-w-0 flex-1 flex-row items-center gap-2 border-line-2 pl-2 pr-1.5 ${fieldFrame} ${control[28].height} hover:bg-surface-2 ${focusRing} ${pressScale}`}>
      <If when={props.leading} else={<If when={props.icon}>{(name) => <Icon name={name()} tone="3" />}</If>}>
        {(leading) => leading()}
      </If>
      <Txt tone={props.text ? "1" : "4"} lines={1} middle grow>{props.text ?? props.placeholder}</Txt>
      <Each of={props.tags ?? []} key={(tag) => tag}>
        {(tag) => <Txt size="small" tone="3">{tag()}</Txt>}
      </Each>
      <Icon name="chevron-right" tone="4" />
    </BaseButton>
  );
}
