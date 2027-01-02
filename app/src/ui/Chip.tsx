import { View, type JSX } from "nsh";
import { Button as BaseButton, Checkbox as BaseCheckbox } from "nsh/base";
import { control, corner } from "./control";
import { Icon } from "./Icon";
import type { MicroIconName } from "./icons";
import { isNarrow } from "./layout";
import { Txt } from "./Txt";
import { focusRing, pressScale } from "./styles";

export function Tag(props: { label: string; testID?: string }) {
  return (
    <View class={`shrink-0 bg-surface-2 px-2 py-0.5 ${corner.round}`}>
      <Txt size="kbd" weight="medium" tone="2" testID={props.testID}>{props.label}</Txt>
    </View>
  );
}

export function ChoicePill(props: { on: boolean; label: string; disabled?: boolean; testID?: string; onPress: () => void }) {
  return (
    <BaseCheckbox testID={props.testID} checked={props.on} disabled={props.disabled} accessibilityLabel={props.label} onChange={props.onPress} indicatorClass="hidden"
      class={`group shrink-0 flex-row items-center border border-line-1 hover:bg-surface-2 checked:border-transparent checked:bg-ink checked:hover:bg-ink checked:hover:opacity-90 disabled:opacity-40 ${control[28].height} ${control[28].pad} ${corner.round} ${focusRing} ${pressScale}`}>
      <Txt weight={props.on ? "medium" : "normal"} tone={props.on ? "on-ink" : "3"} hoverTone={props.on ? undefined : "1"}>{props.label}</Txt>
    </BaseCheckbox>
  );
}

export function Chip(props: {
  label: string;
  accessibilityLabel: string;
  tone?: "default" | "destructive";
  trailingIcon?: MicroIconName;
  tooltip?: JSX.Element;
  busy?: boolean;
  disabled?: boolean;
  testID?: string;
  onPress: () => void;
}) {
  const destructive = () => props.tone === "destructive";
  return (
    <BaseButton
      testID={props.testID}
      accessibilityLabel={props.accessibilityLabel}
      tooltip={props.tooltip}
      busy={props.busy}
      disabled={props.disabled}
      hitSlop={isNarrow() ? 10 : 0}
      onPress={props.onPress}
      class={`group shrink-0 flex-row items-center gap-1 pl-2 disabled:opacity-40 ${control[24].height} ${corner.round} ${focusRing} ${pressScale}`}
      classList={{
        "pr-1.5": props.trailingIcon !== undefined,
        "pr-2": props.trailingIcon === undefined,
        "bg-surface-2 hover:bg-surface-3": !destructive(),
        "bg-destructive/10 hover:bg-destructive/20": destructive(),
      }}
    >
      <Txt size="small" weight={destructive() ? "medium" : "normal"} tone={destructive() ? "destructive" : "2"} hoverTone={destructive() ? undefined : "1"}>{props.label}</Txt>
      <If when={props.trailingIcon}>{(name) => <Icon name={name()} size={12} tone="3" hoverTone="1" />}</If>
    </BaseButton>
  );
}
