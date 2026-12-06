import { View, type JSX } from "nsh";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { Menu } from "../../ui/Menu";
import { Pressable } from "../../ui/Pressable";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";

export function SplitRow(props: {
  icon: IconName;
  label: string;
  accessibilityLabel?: string;
  tooltip?: string;
  disabled?: boolean;
  testID?: string;
  menuLabel: string;
  menuTestID?: string;
  triggerTestID?: string;
  busy?: boolean;
  detail?: JSX.Element;
  onPress: () => void;
  children: JSX.Element;
}) {
  return (
    <View class="group h-8 w-full flex-row items-center rounded-md transition-colors duration-100 hover:bg-surface-2">
      <View class="h-8 min-w-0 flex-1 flex-row">
        <Pressable
          shape="fill"
          label={props.accessibilityLabel ?? props.label}
          testID={props.testID}
          disabled={props.disabled}
          tooltip={props.tooltip ? <Tip label={props.tooltip} placement="bottom" /> : undefined}
          onPress={props.onPress}
        >
          <View class="h-8 w-full flex-row items-center gap-2.5 px-2.5">
            <Icon name={props.icon} size={14} tone="3" hoverTone="1" />
            <Txt tone="2" hoverTone="1" lines={1} grow>
              {props.label}
            </Txt>
            {props.detail}
          </View>
        </Pressable>
      </View>
      <View class="h-4 w-px shrink-0 bg-line-1 opacity-0 transition-opacity duration-100 group-hover:opacity-100" />
      <Menu
        label={props.menuLabel}
        align="end"
        testID={props.menuTestID}
        trigger={
          <View testID={props.triggerTestID} class="h-8 w-7 shrink-0 items-center justify-center rounded-md hover:bg-surface-3 aria-expanded:bg-surface-3">
            <If when={props.busy} else={<Icon name="chevron-down" size={12} tone="4" />}>
              <Icon name="loader" size={14} tone="3" />
            </If>
          </View>
        }
      >
        {props.children}
      </Menu>
    </View>
  );
}

export function RowChevron() {
  return (
    <View class="h-8 w-7 shrink-0 items-center justify-center">
      <Icon name="chevron-down" size={12} tone="4" />
    </View>
  );
}
