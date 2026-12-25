import { View, type JSX } from "nsh";
import { Checkbox as BaseCheckbox } from "nsh/base";
import { Icon } from "./Icon";
import { corner } from "./control";
import { isNarrow } from "./layout";
import { focusRing } from "./styles";

const looks = {
  box: `shrink-0 ${corner.glyph}`,
  content: `w-full min-w-0 flex-row items-center gap-2.5 ${corner.glyph}`,
  row: `h-[34px] w-full flex-row items-center gap-2.5 px-2.5 hover:bg-surface-2 ${corner.box}`,
};

export function Checkbox(props: {
  checked: boolean;
  indeterminate?: boolean;
  disabled?: boolean;
  keepContent?: boolean;
  label: string;
  description?: string;
  row?: boolean;
  testID?: string;
  children?: JSX.Element;
  onChange: (checked: boolean) => void;
}) {
  const look = () => {
    if (props.row) return "row";
    return props.children ? "content" : "box";
  };
  const slop = () => (isNarrow() ? 12 : 4);
  return (
    <BaseCheckbox
      testID={props.testID}
      accessibilityLabel={props.label}
      accessibilityDescription={props.description}
      checked={props.checked}
      indeterminate={props.indeterminate}
      disabled={props.disabled}
      hitSlop={look() === "box" ? slop() : 0}
      class={`${looks[look()]} ${focusRing}`}
      classList={{ "disabled:opacity-40": !props.keepContent }}
      indicatorClass={`size-4 shrink-0 items-center justify-center border border-line-2 bg-raised checked:border-ink checked:bg-ink ${corner.glyph} ${props.keepContent && props.disabled ? "opacity-40" : ""}`}
      indicator={
        <If when={props.indeterminate} else={
          <If when={props.checked}><Icon name="check" size={12} tone="on-ink" /></If>
        }>
          <View class="h-px w-2 bg-ink" />
        </If>
      }
      onChange={(event) => props.onChange(event.checked)}
    >
      {props.children}
    </BaseCheckbox>
  );
}
