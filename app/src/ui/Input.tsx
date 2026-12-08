import { Input as BaseInput } from "nsh/base";
import { composerTextMaxHeight } from "./layout";

export type InputProps = {
  value: string;
  placeholder: string;
  accessibilityLabel?: string;
  disabled?: boolean;
  autoFocus?: boolean;
  variant?: "pill" | "box";
  testID?: string;
  onChange: (value: string) => void;
  onSubmit?: () => void;
};

export function Input(props: InputProps) {
  return (
    <BaseInput
      testID={props.testID}
      value={props.value}
      placeholder={props.placeholder}
      accessibilityLabel={props.accessibilityLabel ?? props.placeholder}
      readonly={props.disabled}
      autoFocus={props.autoFocus}
      multiline
      autoCorrect={false}
      submitBehavior={props.onSubmit ? "submit" : "newline"}
      onChange={({ value }) => props.onChange(value)}
      onSubmit={() => props.onSubmit?.()}
      class="text-[15px] leading-6 text-fg-1 placeholder:text-fg-3 caret-fg-1 selection:bg-focus/25 disabled:opacity-40"
      style={{ maxHeight: composerTextMaxHeight() }}
      classList={{
        "min-w-0 flex-1 min-h-6 py-0 px-2": props.variant !== "box",
        "w-full min-h-[56px] px-0": props.variant === "box",
      }}
    />
  );
}
