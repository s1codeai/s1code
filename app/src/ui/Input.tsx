import { keymap } from "nsh";
import { Input as BaseInput } from "nsh/base";

export type InputProps = {
  value: string;
  placeholder: string;
  accessibilityLabel?: string;
  disabled?: boolean;
  autoFocus?: boolean;
  variant?: "pill" | "box";
  sendKey?: "enter" | "mod-enter";
  testID?: string;
  onChange: (value: string) => void;
  onSubmit?: () => void;
  onComposingChange?: (composing: boolean) => void;
};

export function Input(props: InputProps) {
  let unbind: (() => void) | null = null;
  const modEnter = () => props.sendKey === "mod-enter" && props.onSubmit !== undefined;
  const release = () => {
    unbind?.();
    unbind = null;
  };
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
      submitBehavior={props.onSubmit && !modEnter() ? "submit" : "newline"}
      onChange={({ value }) => props.onChange(value)}
      onSubmit={() => props.onSubmit?.()}
      onFocus={() => {
        release();
        if (modEnter()) unbind = keymap.bind("mod+enter", () => props.onSubmit?.(), { when: "always" });
      }}
      onBlur={release}
      onCompositionChange={({ composing }) => props.onComposingChange?.(composing)}
      class="text-[14px] leading-[22px] text-fg-1 placeholder:text-fg-4 caret-fg-1 selection:bg-focus/25 disabled:opacity-40"
      classList={{
        "min-w-0 flex-1 min-h-7 max-h-[358px] py-[3px] px-1": props.variant !== "box",
        "w-full min-h-[76px] max-h-[358px] px-1.5 pt-1": props.variant === "box",
      }}
    />
  );
}
