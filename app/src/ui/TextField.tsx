import { computed, signal, View, type InputRef, type JSX } from "nsh";
import { Input as BaseInput } from "nsh/base";
import { HoldOpen } from "../lib/input";
import { watch } from "../lib/reactive";
import { failureSlot, pressing, type FailureSlot } from "./failure";
import { Icon } from "./Icon";
import { control } from "./control";
import { NavRows } from "./ListItem";
import { scrollbarTheme } from "./scrollbar";
import { DialogSubmit, fieldFocus, fieldFrame, textFrame } from "./styles";
import { Tip } from "./Tip";

export type TextFieldProps = {
  value: string;
  unsaved?: string | null;
  placeholder: string;
  label: string;
  mono?: boolean;
  multiline?: boolean;
  tall?: boolean;
  short?: boolean;
  masked?: boolean;
  disabled?: boolean;
  width?: "full" | "medium" | "small" | "tiny";
  variant?: "box" | "bare";
  testID?: string;
  submitOnly?: boolean;
  autoFocus?: boolean;
  inputRef?: (ref: InputRef) => void;
  failure?: FailureSlot;
  onCommit?: (value: string) => void;
  onEdit?: (value: string) => void;
  onDraft?: (value: string | null) => void;
};

export function TextField(props: TextFieldProps) {
  const hold = HoldOpen();
  const original = signal<string | null>(null);
  const draft = signal<string | null>(null);
  const written = () => draft() ?? props.unsaved ?? null;
  const text = () => written() ?? props.value;
  watch(computed(() => original() !== null && text() !== original()), (edited) => { if (edited) return hold?.(); });
  const type = (value: string | null) => {
    draft.set(value);
    props.onDraft?.(value);
  };
  const failure = props.failure ?? failureSlot();
  const submitDialog = props.onCommit ? undefined : DialogSubmit();
  const submitBehavior = () => {
    if (props.multiline) return "newline";
    return props.submitOnly || submitDialog ? "submit" : "blurAndSubmit";
  };
  const commit = (submit = false) => {
    const next = submit && props.submitOnly ? text() : written();
    type(null);
    if (next !== null && (next !== props.value || (submit && props.submitOnly)) && (submit || !props.submitOnly)) pressing(failure, () => props.onCommit?.(next));
  };
  return (
    <BaseInput
      ref={props.inputRef}
      testID={props.testID}
      value={text()}
      placeholder={props.placeholder}
      accessibilityLabel={props.label}
      accessibilityDescription={failure.text()}
      tooltip={failure.text() ? <Tip label={failure.text() ?? ""} placement="top" /> : undefined}
      readonly={props.disabled}
      multiline={props.multiline}
      scrollbar={scrollbarTheme}
      masked={props.masked}
      autoComplete={props.masked === undefined ? undefined : "off"}
      autoFocus={props.autoFocus}
      autoCorrect={false}
      submitBehavior={submitBehavior()}
      onChange={({ value }) => {
        failure.clear();
        if (original() === null) original.set(text());
        if (props.onEdit) props.onEdit(value);
        else type(value);
      }}
      onSubmit={() => (submitDialog ? submitDialog() : commit(true))}
      onBlur={() => commit()}
      class="min-w-0 px-[9px] text-fg-1 placeholder:text-fg-4 caret-fg-1 selection:bg-focus/25"
      classList={{
        [props.multiline ? textFrame : fieldFrame]: props.variant !== "bare",
        [`border-line-2 ${fieldFocus}`]: props.variant !== "bare" && !failure.text(),
        "border-destructive": props.variant !== "bare" && Boolean(failure.text()),
        [control[28].height]: !props.multiline,
        "max-h-48 py-2": props.multiline === true && props.tall !== true,
        "min-h-24": props.multiline === true && props.tall !== true && props.short !== true,
        "min-h-16": props.short === true,
        "min-h-0 flex-1 py-2.5 leading-5": props.tall === true,
        "font-mono text-[12px]": props.mono === true,
        "text-[13px]": props.mono !== true,
        "w-[260px]": props.width === undefined || props.width === "medium",
        "w-[150px]": props.width === "small",
        "w-[64px]": props.width === "tiny",
        "flex-1": props.width === "full",
        "opacity-50": props.disabled === true,
      }}
    />
  );
}

export type SearchFieldProps = {
  inputRef?: (ref: InputRef) => void;
  trailing?: JSX.Element;
  value: string;
  placeholder: string;
  variant?: "box" | "underline" | "plain";
  autoFocus?: boolean;
  testID?: string;
  onChange: (value: string) => void;
  onSubmit?: () => void;
  onFocusChange?: (focused: boolean) => void;
  onCompositionChange?: (composing: boolean) => void;
};

export function SearchField(props: SearchFieldProps) {
  const underline = () => props.variant === "underline";
  const plain = () => props.variant === "plain";
  const nav = NavRows();
  return (
    <View
      class="min-w-0 flex-row items-center"
      classList={{
        [`flex-1 border-line-2 pl-2 ${fieldFrame} ${control[28].height} ${fieldFocus}`]: !underline() && !plain(),
        "gap-2": !nav,
        "gap-[11px]": nav,
        "h-10 shrink-0 border-b border-line-1 px-1": underline(),
        "h-10 flex-1 px-1": plain(),
      }}
    >
      <Icon name="search" tone="4" />
      <BaseInput
        ref={props.inputRef}
        testID={props.testID}
        value={props.value}
        placeholder={props.placeholder}
        accessibilityLabel={props.placeholder}
        autoFocus={props.autoFocus}
        autoCorrect={false}
        submitBehavior="submit"
        onChange={({ value }) => props.onChange(value)}
        onSubmit={() => props.onSubmit?.()}
        onFocus={() => props.onFocusChange?.(true)}
        onBlur={() => { props.onFocusChange?.(false); props.onCompositionChange?.(false); }}
        onCompositionChange={({ composing }) => props.onCompositionChange?.(composing)}
        class="h-full min-w-0 flex-1 text-[13px] text-fg-1 placeholder:text-fg-4 caret-fg-1 selection:bg-focus/25"
        classList={{ "pr-[9px]": !underline() && !plain() }}
      />
      {props.trailing}
    </View>
  );
}
