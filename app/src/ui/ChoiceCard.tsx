import { View, type JSX } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { Txt } from "./Txt";
import { focusRing } from "./styles";

export function ChoiceCard(props: {
  label: string;
  description?: string;
  leading?: JSX.Element;
  trailing?: JSX.Element;
  selected: boolean;
  disabled?: boolean;
  testID?: string;
  onPress: () => void;
}) {
  return (
    <BaseButton
      testID={props.testID}
      selected={props.selected}
      disabled={props.disabled}
      accessibilityLabel={props.label}
      role="radio"
      onPress={props.onPress}
      class={`min-w-0 flex-1 flex-row items-center gap-3 rounded-lg border px-3 py-2.5 transition-colors duration-100 disabled:opacity-60 ${focusRing}`}
      classList={{
        "border-ink bg-raised shadow-sm": props.selected,
        "cursor-pointer border-line-2 bg-raised hover:bg-surface-1 active:bg-surface-2": !props.selected && props.disabled !== true,
        "border-line-1 bg-surface-1": props.disabled === true,
      }}
    >
      {props.leading}
      <View class="min-w-0 flex-1 gap-0.5">
        <Txt weight="medium" lines={1}>{props.label}</Txt>
        <If when={props.description}>{(text) => <Txt size="small" tone="3" lines={1}>{text()}</Txt>}</If>
      </View>
      {props.trailing}
    </BaseButton>
  );
}
