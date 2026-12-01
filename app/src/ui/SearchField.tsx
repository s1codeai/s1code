import { View } from "nsh";
import { Input as BaseInput } from "nsh/base";
import { Icon } from "./Icon";

export type SearchFieldProps = {
  value: string;
  placeholder: string;
  accessibilityLabel?: string;
  testID?: string;
  onChange: (value: string) => void;
};

export function SearchField(props: SearchFieldProps) {
  return (
    <View class="mb-2.5 h-7 flex-row items-center gap-[7px] rounded-(--radius-row) border border-line-2 bg-raised pl-[9px]">
      <Icon name="search" size={14} tone="4" />
      <BaseInput
        testID={props.testID}
        value={props.value}
        placeholder={props.placeholder}
        accessibilityLabel={props.accessibilityLabel ?? props.placeholder}
        autoCorrect={false}
        submitBehavior="submit"
        onChange={({ value }) => props.onChange(value)}
        class="h-full min-w-0 flex-1 pr-[9px] text-[13px] text-fg-1 placeholder:text-fg-4 caret-fg-1 selection:bg-focus/25"
      />
    </View>
  );
}
