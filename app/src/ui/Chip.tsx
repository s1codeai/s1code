import { type JSX } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { Icon } from "./Icon";
import type { MicroIconName } from "./icons";
import { isNarrow } from "./layout";
import { Txt } from "./Txt";
import { focusRing } from "./styles";

export function Chip(props: { label: string; accessibilityLabel: string; trailingIcon?: MicroIconName; tooltip?: JSX.Element; testID?: string; onPress: () => void }) {
  return (
    <BaseButton
      testID={props.testID}
      accessibilityLabel={props.accessibilityLabel}
      tooltip={props.tooltip}
      hitSlop={isNarrow() ? 10 : 0}
      onPress={props.onPress}
      class={`group h-6 shrink-0 flex-row items-center gap-1 rounded-full bg-surface-2 pl-2 pr-1.5 transition-colors duration-100 hover:bg-surface-3 ${focusRing}`}
    >
      <Txt size="small" tone="2" hoverTone="1">{props.label}</Txt>
      <If when={props.trailingIcon}>{(name) => <Icon name={name()} size={12} tone="3" hoverTone="1" />}</If>
    </BaseButton>
  );
}
