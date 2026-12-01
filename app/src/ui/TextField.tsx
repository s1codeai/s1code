import { signal, View } from "nsh";
import { Input as BaseInput } from "nsh/base";
import { Icon } from "./Icon";

export type TextFieldProps = {
  value: string;
  placeholder: string;
  label: string;
  mono?: boolean;
  width?: "full" | "medium" | "small";
  testID?: string;
  onCommit: (value: string) => void;
};

export function TextField(props: TextFieldProps) {
  const draft = signal<string | null>(null);
  const commit = () => {
    const next = draft();
    draft.set(null);
    if (next !== null && next !== props.value) props.onCommit(next);
  };
  return (
    <BaseInput
      testID={props.testID}
      value={draft() ?? props.value}
      placeholder={props.placeholder}
      accessibilityLabel={props.label}
      autoCorrect={false}
      submitBehavior="blurAndSubmit"
      onChange={({ value }) => draft.set(value)}
      onSubmit={commit}
      onBlur={commit}
      class="h-7 min-w-0 rounded-(--radius-row) border border-line-2 bg-raised px-[9px] text-fg-1 placeholder:text-fg-4 caret-fg-1 selection:bg-focus/25 focus:border-fg-4"
      classList={{
        "font-mono text-[12px]": props.mono === true,
        "text-[13px]": props.mono !== true,
        "w-[260px]": props.width === undefined || props.width === "medium",
        "w-[150px]": props.width === "small",
        "flex-1": props.width === "full",
      }}
    />
  );
}

export type InputFieldProps = {
  value: string;
  placeholder: string;
  label: string;
  autoFocus?: boolean;
  testID?: string;
  onChange: (value: string) => void;
  onSubmit?: () => void;
};

export function InputField(props: InputFieldProps) {
  return (
    <BaseInput
      testID={props.testID}
      value={props.value}
      placeholder={props.placeholder}
      accessibilityLabel={props.label}
      autoFocus={props.autoFocus}
      autoCorrect={false}
      submitBehavior="submit"
      onChange={({ value }) => props.onChange(value)}
      onSubmit={() => props.onSubmit?.()}
      class="h-8 rounded-(--radius-row) border border-line-2 bg-raised px-2.5 text-[13px] text-fg-1 placeholder:text-fg-4 caret-fg-1 selection:bg-focus/25 focus:border-fg-4"
    />
  );
}

export type SearchFieldProps = {
  value: string;
  placeholder: string;
  variant?: "box" | "underline";
  autoFocus?: boolean;
  testID?: string;
  onChange: (value: string) => void;
  onSubmit?: () => void;
};

export function SearchField(props: SearchFieldProps) {
  const underline = () => props.variant === "underline";
  return (
    <View
      class="min-w-0 flex-row items-center"
      classList={{
        "h-7 flex-1 gap-[7px] rounded-(--radius-row) border border-line-2 bg-raised pl-[9px]": !underline(),
        "h-9 shrink-0 gap-2 border-b border-line-1 px-1": underline(),
      }}
    >
      <Icon name="search" size={14} tone="4" />
      <BaseInput
        testID={props.testID}
        value={props.value}
        placeholder={props.placeholder}
        accessibilityLabel={props.placeholder}
        autoFocus={props.autoFocus}
        autoCorrect={false}
        submitBehavior="submit"
        onChange={({ value }) => props.onChange(value)}
        onSubmit={() => props.onSubmit?.()}
        class="h-full min-w-0 flex-1 text-[13px] text-fg-1 placeholder:text-fg-4 caret-fg-1 selection:bg-focus/25"
        classList={{ "pr-[9px]": !underline() }}
      />
    </View>
  );
}
