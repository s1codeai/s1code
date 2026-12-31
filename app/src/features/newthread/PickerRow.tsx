import { View, type JSX } from "nsh";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { Txt } from "../../ui/Txt";

export function PickerRow(props: { icon?: IconName; leading?: JSX.Element; label: string; detail?: string; tone?: "1" | "2" | "3"; checked?: boolean; trailing?: JSX.Element; testID?: string }) {
  return (
    <View testID={props.testID} class="h-8 w-full min-w-0 flex-row items-center gap-2">
      <If when={props.leading} else={<If when={props.icon}>{(name) => <Icon name={name()} size={16} tone="3" />}</If>}>
        {(leading) => leading()}
      </If>
      <Txt grow lines={1} middle tone={props.tone ?? "1"}>{props.label}</Txt>
      <If when={props.detail}>{(detail) => <View class="min-w-0 max-w-[55%] shrink-0"><Txt size="small" tone="3" lines={1} middle>{detail()}</Txt></View>}</If>
      <If when={props.checked}><Icon name="check" size={16} tone="2" /></If>
      {props.trailing}
    </View>
  );
}
