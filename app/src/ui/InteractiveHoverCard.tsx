import { Overlay, Scroll, signal, View, type JSX, type ViewRef } from "nsh";
import { pending } from "../lib/timers";
import { hoverHeight, hoverMargin } from "./layout";
import { focusRing, floating } from "./styles";

export function InteractiveHoverCard(props: {
  label: string;
  testID?: string;
  cardID?: string;
  trigger: JSX.Element;
  triggerClass?: string;
  placement?: "top" | "left";
  hover?: boolean;
  onPointerPress?: () => void;
  delay?: number;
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
  const hoverTimer = pending();

  function showWithKeyboard() {
    closeTimer.cancel();
    openedWithKeyboard = true;
    open.set(true);
    focusFrame.frame(() => first?.focus());
  }

  function close() {
    closeTimer.cancel();
    hoverTimer.cancel();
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
    if (props.hover === false) return;
    hold();
    if (props.delay) hoverTimer.after(props.delay, () => open.set(true));
    else open.set(true);
  }

  function leave() {
    hoverTimer.cancel();
    hovered = false;
    maybeClose();
  }

  const visible = () => open() && (openedWithKeyboard || props.hover !== false);

  return (
    <View
      class={props.triggerClass ? "min-w-0 flex-1" : undefined}
      onFocusIn={() => { focusWithin = true; }}
      onFocusOut={() => { focusWithin = false; maybeClose(); }}
    >
      <View
        ref={(ref) => { anchor = ref; }}
        testID={props.testID}
        accessibilityLabel={props.label}
        role="button"
        accessibilityState={{ expanded: visible(), hasPopup: true }}
        class={`cursor-pointer ${props.triggerClass ?? "rounded-full transition-colors duration-100 hover:bg-surface-2 active:bg-surface-3 aria-expanded:bg-surface-2"} ${focusRing}`}
        onPress={(event) => {
          if (event.clickCount === 0) showWithKeyboard();
          else if (props.onPointerPress) {
            close();
            props.onPointerPress();
          }
        }}
        onMouseEnter={enter}
        onMouseLeave={leave}
      >
        {props.trigger}
      </View>
      <If when={visible()}>
        <Overlay
          anchor={anchor}
          placement={props.placement ?? "top"}
          align="end"
          offset={5}
          margin={hoverMargin()}
          onPressOutside={close}
          onCancel={() => {
            const restoreFocus = focusWithin || openedWithKeyboard;
            close();
            if (restoreFocus) anchor?.focus();
          }}
          onMouseEnter={hold}
          onMouseLeave={leave}
          class={`rounded-xl ${floating} shadow-lg`}
          testID={props.cardID}
        >
          <Scroll class="min-h-0 min-w-0" style={{ maxHeight: hoverHeight() }}>
            {props.children(activate, (button) => { first = button; })}
          </Scroll>
        </Overlay>
      </If>
    </View>
  );
}
