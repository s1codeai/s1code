import { View } from "nsh";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { Spinner, Swap } from "./motion";

export function UpdateMark(props: { icon: IconName; failed: boolean; active: boolean }) {
  return (
    <View testID="updates-button-mark" class="size-[22px] items-center justify-center rounded-full"
      classList={{ "bg-update-fill": !props.failed, "bg-update-error-fill": props.failed }}>
      <Swap value={props.active ? "busy" : props.icon}>
        <If when={props.active} else={<Icon name={props.icon} size={14} tone="on-material" />}>
          <Spinner testID="updates-button-progress" size={14} tone="on-material" />
        </If>
      </Swap>
    </View>
  );
}
