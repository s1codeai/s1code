import { View } from "nsh";
import { Checkbox as BaseCheckbox } from "nsh/base";
import { Icon } from "./Icon";
import { isNarrow } from "./layout";
import { focusRing } from "./styles";

export function Checkbox(props: {
  checked: boolean;
  indeterminate?: boolean;
  disabled?: boolean;
  label: string;
  testID?: string;
  onChange: (checked: boolean) => void;
}) {
  return (
    <BaseCheckbox
      testID={props.testID}
      accessibilityLabel={props.label}
      checked={props.checked}
      indeterminate={props.indeterminate}
      disabled={props.disabled}
      classList={{ "cursor-pointer": !props.disabled }}
      hitSlop={isNarrow() ? 12 : 4}
      class={`shrink-0 rounded-(--radius-glyph) ${focusRing} disabled:opacity-40`}
      indicatorClass="size-4 items-center justify-center rounded-(--radius-glyph) border border-line-2 bg-raised checked:border-ink checked:bg-ink"
      indicator={
        <If when={props.indeterminate} else={
          <If when={props.checked}><Icon name="check" size={12} tone="on-ink" /></If>
        }>
          <View class="h-px w-2 bg-ink" />
        </If>
      }
      onChange={(event) => props.onChange(event.checked)}
    />
  );
}
