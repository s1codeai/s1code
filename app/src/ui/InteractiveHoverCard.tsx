import { Scroll, signal, untracked, View, type JSX, type ViewRef } from "nsh";
import { HoverCard as BaseHoverCard } from "nsh/base";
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
  align?: "start" | "end";
  offset?: number;
  hover?: boolean;
  onPointerPress?: () => void;
  delay?: number;
  children: (close: () => void, first: (button: ViewRef) => void) => JSX.Element;
}) {
  const open = signal(false);
  const keyboard = signal(false);
  let anchor: ViewRef | undefined;
  let first: ViewRef | undefined;
  let focusWithin = false;
  const focusFrame = pending();

  function close() {
    focusFrame.cancel();
    keyboard.set(false);
    open.set(false);
  }

  function leave(restoreFocus: boolean) {
    close();
    if (restoreFocus) anchor?.focus();
  }

  const visible = () => open() && (keyboard() || props.hover !== false);

  return (
    <View
      class={props.triggerClass ? "min-w-0 flex-1" : undefined}
      onFocusIn={() => { focusWithin = true; }}
      onFocusOut={() => {
        focusWithin = false;
        if (untracked(keyboard)) close();
      }}
    >
      <BaseHoverCard
        open={visible()}
        openDelay={props.hover === false ? Infinity : props.delay ?? 0}
        closeDelay={160}
        placement={props.placement ?? "top"}
        align={props.align ?? "end"}
        offset={props.offset ?? 5}
        margin={hoverMargin()}
        popupClass={`rounded-xl ${floating} shadow-lg`}
        onOpenChange={(event) => {
          if (event.open) open.set(true);
          else if (event.reason !== "hover") leave(event.reason === "cancel" && (focusWithin || untracked(keyboard)));
          else if (!untracked(keyboard)) close();
        }}
        trigger={
          <View
            ref={(ref) => { anchor = ref; }}
            testID={props.testID}
            accessibilityLabel={props.label}
            role="button"
            accessibilityState={{ expanded: visible(), hasPopup: true }}
            class={`cursor-pointer ${props.triggerClass ?? "rounded-full transition-colors duration-100 hover:bg-surface-2 active:bg-surface-3 aria-expanded:bg-surface-2"} ${focusRing}`}
            onPress={(event) => {
              if (event.clickCount === 0) {
                keyboard.set(true);
                open.set(true);
                focusFrame.frame(() => first?.focus());
              } else if (props.onPointerPress) {
                close();
                props.onPointerPress();
              }
            }}
          >
            {props.trigger}
          </View>
        }
      >
        <Scroll testID={props.cardID} class="min-h-0 min-w-0" style={{ maxHeight: hoverHeight() }}>
          {props.children(() => leave(untracked(keyboard)), (button) => { first = button; })}
        </Scroll>
      </BaseHoverCard>
    </View>
  );
}
