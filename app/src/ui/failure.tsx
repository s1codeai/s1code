import { cleanup, signal, View } from "nsh";
import { slow } from "../lib/reactive";
import { Icon } from "./Icon";
import { Spinner } from "./motion";
import { Tip } from "./Tip";

export type FailureSlot = {
  text: () => string | undefined;
  show: (text: () => string) => void;
  clear: () => void;
  live: () => boolean;
};

let pressed: FailureSlot | null = null;

export function failureSlot(): FailureSlot {
  const shown = signal<{ text: () => string } | null>(null);
  let live = true;
  cleanup(() => (live = false));
  return {
    text: () => shown()?.text(),
    show: (text) => shown.set({ text }),
    clear: () => shown.set(null),
    live: () => live,
  };
}

export function pressedSlot(): FailureSlot | null {
  return pressed;
}

export function pressing(slot: FailureSlot, run: () => void) {
  const outer = pressed;
  pressed = slot;
  slot.clear();
  try {
    run();
  } finally {
    pressed = outer;
  }
}

export function ControlMark(props: { slot: FailureSlot; busy?: boolean; testID?: string }) {
  const waiting = slow(() => props.busy === true);
  return (
    <If when={waiting()} else={<FailureMark slot={props.slot} testID={props.testID ? `${props.testID}-failed` : undefined} />}>
      <Spinner testID={props.testID ? `${props.testID}-busy` : undefined} />
    </If>
  );
}

export function FailureMark(props: { slot: FailureSlot; testID?: string }) {
  return (
    <If when={props.slot.text()}>
      {(text) => (
        <View
          testID={props.testID ?? "failure-mark"}
          role="image"
          accessibilityLabel={text()}
          tooltip={<Tip label={text()} placement="top" />}
          class="size-3.5 shrink-0 items-center justify-center"
        >
          <Icon name="alert-circle" size={14} tone="destructive" />
        </View>
      )}
    </If>
  );
}
