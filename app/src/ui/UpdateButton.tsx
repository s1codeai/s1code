import { View, type JSX, type ViewRef } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { isNarrow } from "./layout";
import { Spinner, Swap } from "./motion";
import { focusRing } from "./styles";

export function UpdateButton(props: {
  label: string;
  detail: string;
  tooltip?: JSX.Element;
  icon: IconName;
  failed: boolean;
  active: boolean;
  buttonRef: (view: ViewRef) => void;
  onPress: () => void;
}) {
  return (
    <BaseButton
      ref={props.buttonRef}
      testID="sidebar-updates"
      accessibilityLabel={props.active ? props.detail : props.label}
      accessibilityDescription={props.detail}
      tooltip={props.tooltip}
      hitSlop={isNarrow() ? 8 : 0}
      onPress={props.onPress}
      class={`group size-7 shrink-0 cursor-pointer items-center justify-center rounded-full hover:opacity-85 active:opacity-70 ${focusRing}`}
    >
      <View testID="updates-button-mark" class="size-[22px] items-center justify-center rounded-full"
        classList={{ "bg-update-fill": !props.failed, "bg-update-error-fill": props.failed }}>
        <Swap value={props.active ? "busy" : props.icon}>
          <If when={props.active} else={<Icon name={props.icon} size={14} tone="on-material" />}>
            <Spinner testID="updates-button-progress" size={14} tone="on-material" />
          </If>
        </Swap>
      </View>
    </BaseButton>
  );
}
