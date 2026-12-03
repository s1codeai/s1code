import { signal, View, type JSX } from "nsh";
import { Icon } from "../../ui/Icon";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";

export function SectionHeader(props: { label: string; open: boolean; testID: string; onToggle: () => void; trailing?: JSX.Element }) {
  const hovered = signal(false);
  return (
    <View
      class="min-h-8 flex-row items-center pl-2 pr-1"
      onMouseEnter={() => hovered.set(true)}
      onMouseLeave={() => hovered.set(false)}
    >
      <Pressable testID={props.testID} label={props.label} shape="fill" onPress={props.onToggle}>
        <Txt tone="3" hoverTone="2" lines={1}>
          {props.label}
        </Txt>
        <If when={hovered() || !props.open}>
          <Icon name={props.open ? "chevron-down" : "chevron-right"} size={12} tone="4" hoverTone="2" />
        </If>
      </Pressable>
      {props.trailing}
    </View>
  );
}
