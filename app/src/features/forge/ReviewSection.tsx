import { View, type JSX, type ViewRef } from "nsh";
import { Icon } from "../../ui/Icon";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";

export function ReviewSection(props: {
  open: boolean; toggle: () => void; label: string; children: JSX.Element;
  note?: string; actions?: JSX.Element; sectionRef?: (view: ViewRef) => void; testID?: string;
}) {
  return <View class="min-w-0 gap-2" ref={props.sectionRef} testID={props.testID}>
    <View class="min-w-0 flex-row items-center gap-1">
      <Pressable shape="fill" label={props.label} expanded={props.open} onPress={props.toggle}>
        <View class="min-w-0 min-h-7 flex-1 flex-row items-center gap-1">
          <Icon name={props.open ? "chevron-down" : "chevron-right"} size={12} tone="3" />
          <Txt weight="medium" lines={1} shrink>{props.label}</Txt>
          <Txt size="small" tone="3" lines={1} shrink>{props.note}</Txt>
        </View>
      </Pressable>
      {props.actions}
    </View>
    <If when={props.open}>{props.children}</If>
  </View>;
}
