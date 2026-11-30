import { View, type JSX } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { isNarrow } from "./layout";
import { Txt } from "./Txt";

export type ListItemProps = {
  label: string;
  icon?: IconName;
  leading?: JSX.Element;
  trailing?: JSX.Element;
  indent?: boolean;
  selected?: boolean;
  disabled?: boolean;
  muted?: boolean;
  testID?: string;
  onPress?: () => void;
};

export function ListItem(props: ListItemProps) {
  return (
    <BaseButton
      testID={props.testID}
      disabled={props.disabled}
      selected={props.selected}
      accessibilityLabel={props.label}
      onPress={props.onPress}
      class="group w-full flex-row items-center gap-2 rounded-(--radius-row) px-2 transition-colors duration-100 hover:bg-surface-2 active:bg-surface-3 selected:bg-surface-3 focus-visible:ring-2 focus-visible:ring-focus disabled:opacity-40"
      classList={{ "h-[30px]": !isNarrow(), "h-11": isNarrow(), "pl-[25px]": props.indent === true }}
    >
      <If when={props.icon}>{(name) => <Icon name={name()} tone="3" hoverTone="1" />}</If>
      {props.leading}
      <Txt grow lines={1} fade tone={props.muted ? "2" : "1"}>
        {props.label}
      </Txt>
      <If when={props.trailing}>
        <View class="shrink-0 flex-row items-center gap-1.5">{props.trailing}</View>
      </If>
    </BaseButton>
  );
}
