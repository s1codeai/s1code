import { signal } from "nsh";
import { Input as BaseInput } from "nsh/base";

export type InlineInputProps = {
  value: string;
  label: string;
  testID?: string;
  onDone: (value: string | null) => void;
};

export function InlineInput(props: InlineInputProps) {
  const draft = signal(props.value);
  let done = false;
  const finish = (value: string | null) => {
    if (done) return;
    done = true;
    props.onDone(value);
  };
  return (
    <BaseInput
      testID={props.testID}
      value={draft()}
      placeholder=""
      accessibilityLabel={props.label}
      autoFocus
      selectTextOnFocus
      autoCorrect={false}
      submitBehavior="blurAndSubmit"
      onChange={({ value }) => draft.set(value)}
      onSubmit={() => finish(draft())}
      onBlur={() => finish(draft())}
      onKeyDown={(event) => {
        if (event.key === "Escape") finish(null);
      }}
      class="min-w-0 flex-1 p-0 text-[13px] leading-[18px] text-fg-1 caret-fg-1 selection:bg-focus/25"
    />
  );
}
