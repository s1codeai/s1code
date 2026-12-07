import { Overlay, signal, View, type JSX, type ViewRef } from "nsh";
import { pending } from "../lib/timers";
import { focusRing, raised } from "./styles";

export function InteractiveHoverCard(props: {
  label: string;
  testID?: string;
  cardID?: string;
  trigger: JSX.Element;
  children: (close: () => void, first: (button: ViewRef) => void) => JSX.Element;
}) {
  const open = signal(false);
  let anchor: ViewRef | undefined;
  let first: ViewRef | undefined;
  let openedWithKeyboard = false;
  let focusWithin = false;
  let hovered = false;
  const focusFrame = pending();
  const closeTimer = pending();

  function showWithKeyboard() {
    closeTimer.cancel();
    openedWithKeyboard = true;
    open.set(true);
    focusFrame.frame(() => first?.focus());
  }

  function close() {
    closeTimer.cancel();
    focusFrame.cancel();
    hovered = false;
    openedWithKeyboard = false;
    open.set(false);
  }

  function activate() {
    const restoreFocus = openedWithKeyboard;
    close();
    if (restoreFocus) anchor?.focus();
  }

  function maybeClose() {
    closeTimer.after(160, () => {
      if (!focusWithin && !hovered) close();
    });
  }

  function hold() {
    closeTimer.cancel();
    hovered = true;
  }

  function enter() {
    hold();
    open.set(true);
  }

  function leave() {
    hovered = false;
    maybeClose();
  }

  return (
    <View
      onFocusIn={() => { focusWithin = true; }}
      onFocusOut={() => { focusWithin = false; maybeClose(); }}
    >
      <View
        ref={(ref) => { anchor = ref; }}
        testID={props.testID}
        accessibilityLabel={props.label}
        role="button"
        accessibilityState={{ expanded: open(), hasPopup: true }}
        class={`cursor-pointer rounded-full transition-colors duration-100 hover:bg-surface-2 active:bg-surface-3 aria-expanded:bg-surface-2 ${focusRing}`}
        onPress={(event) => { if (event.clickCount === 0) showWithKeyboard(); }}
        onMouseEnter={enter}
        onMouseLeave={leave}
      >
        {props.trigger}
      </View>
      <If when={open()}>
        <Overlay
          anchor={anchor}
          placement="top"
          align="end"
          offset={5}
          margin={8}
          onPressOutside={close}
          onCancel={() => {
            const restoreFocus = focusWithin || openedWithKeyboard;
            close();
            if (restoreFocus) anchor?.focus();
          }}
          onMouseEnter={hold}
          onMouseLeave={leave}
          class={`rounded-xl ${raised} shadow-lg`}
          testID={props.cardID}
        >
          {props.children(activate, (button) => { first = button; })}
        </Overlay>
      </If>
    </View>
  );
}
