import { keymap, signal, type ViewRef } from "nsh";
import { watch } from "../lib/reactive";
import { Input as BaseInput } from "nsh/base";
import { composerTextMaxHeight } from "./layout";
import { scrollbarTheme } from "./scrollbar";

export type InputProps = {
  value: string;
  placeholder: string;
  accessibilityLabel?: string;
  disabled?: boolean;
  autoFocus?: boolean;
  inputRef?: (view: ViewRef) => void;
  variant?: "pill" | "box" | "line";
  small?: boolean;
  testID?: string;
  onChange: (value: string) => void;
  onSubmit?: () => void;
  onShortcutSubmit?: () => void;
  onFocusChange?: (focused: boolean) => void;
};

export function Input(props: InputProps) {
  const focused = signal(false);
  watch(() => focused() && props.onShortcutSubmit, (submit) => {
    if (submit) return keymap.bind("mod+enter", submit, { when: "always", overFocused: true });
  });
  return (
    <BaseInput
      testID={props.testID}
      value={props.value}
      placeholder={props.placeholder}
      accessibilityLabel={props.accessibilityLabel ?? props.placeholder}
      readonly={props.disabled}
      autoFocus={props.autoFocus}
      ref={props.inputRef}
      multiline
      scrollbar={scrollbarTheme}
      autoCorrect={false}
      submitBehavior={props.onSubmit ? "submit" : "newline"}
      onChange={({ value }) => props.onChange(value)}
      onSubmit={() => props.onSubmit?.()}
      onFocus={() => { focused.set(true); props.onFocusChange?.(true); }}
      onBlur={() => { focused.set(false); props.onFocusChange?.(false); }}
      class="text-fg-1 placeholder:text-fg-3 caret-fg-1 selection:bg-focus/25 disabled:opacity-40"
      style={{ maxHeight: composerTextMaxHeight() }}
      classList={{
        "text-[15px] leading-6": props.small !== true,
        "text-[13px] leading-5": props.small === true,
        "min-w-0 flex-1 min-h-6 py-0 px-2": props.variant === undefined || props.variant === "pill",
        "min-w-0 flex-1 min-h-5 p-0": props.variant === "line",
        "w-full min-h-[56px] px-0": props.variant === "box",
      }}
    />
  );
}
