import { keymap } from "nsh";
import { Input as BaseInput } from "nsh/base";
import { isCompact } from "./layout";

export type InputProps = {
  value: string;
  placeholder: string;
  accessibilityLabel?: string;
  disabled?: boolean;
  sendKey?: "enter" | "mod-enter";
  testID?: string;
  onChange: (value: string) => void;
  onSubmit?: () => void;
  onComposingChange?: (composing: boolean) => void;
  onCaretChange?: (caret: number) => void;
  selectedRange?: { start: number; end?: number };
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
      selectedRange={props.selectedRange}
      onSelectionChange={({ end }) => props.onCaretChange?.(end)}
      onCompositionChange={({ composing }) => props.onComposingChange?.(composing)}
      class="min-h-9 max-h-[132px] px-2 pt-1.5 pb-0.5 text-fg-1 placeholder:text-fg-4 caret-fg-1 selection:bg-focus/25 disabled:opacity-40"
      classList={{
        "text-[15px] leading-6": !isCompact(),
        "text-[14px] leading-[22px]": isCompact(),
      }}
    />
  );
}
