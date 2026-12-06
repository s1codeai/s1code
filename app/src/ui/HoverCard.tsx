import { cleanup, Overlay, signal, View, type JSX, type ViewRef } from "nsh";

export function HoverCard(props: {
  label: string;
  testID?: string;
  cardID?: string;
  trigger: JSX.Element;
  children: (close: () => void, first: (button: ViewRef) => void) => JSX.Element;
}) {
  const open = signal(false);
  let anchor: ViewRef | undefined;
  let first: ViewRef | undefined;
  let focusFrame: number | undefined;
  let openedWithKeyboard = false;
  let closeTimer: ReturnType<typeof setTimeout> | undefined;
  let focusWithin = false;
  let hovered = false;

  function showWithKeyboard() {
    clearTimeout(closeTimer);
    openedWithKeyboard = true;
    open.set(true);
    if (focusFrame !== undefined) cancelAnimationFrame(focusFrame);
    focusFrame = requestAnimationFrame(() => first?.focus());
  }

  function close() {
    clearTimeout(closeTimer);
    if (focusFrame !== undefined) cancelAnimationFrame(focusFrame);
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
    clearTimeout(closeTimer);
    closeTimer = setTimeout(() => {
      if (!focusWithin && !hovered) close();
    }, 160);
  }

  function hold() {
    clearTimeout(closeTimer);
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

  cleanup(() => {
    clearTimeout(closeTimer);
    if (focusFrame !== undefined) cancelAnimationFrame(focusFrame);
  });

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
        class="cursor-pointer rounded-full transition-colors duration-100 hover:bg-surface-2 active:bg-surface-3 aria-expanded:bg-surface-2 focus-visible:ring-2 focus-visible:ring-focus"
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
          class="rounded-xl border border-line-1 bg-raised shadow-lg"
          testID={props.cardID}
        >
          {props.children(activate, (button) => { first = button; })}
        </Overlay>
      </If>
    </View>
  );
}
