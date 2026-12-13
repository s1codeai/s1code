import { signal, View, type JSX } from "nsh";
import { IconGroup } from "../../ui/IconGroup";
import { Chevron } from "../../ui/motion";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";

export function SectionHeader(props: { label: string; open: boolean; testID: string; onToggle: () => void; trailing?: JSX.Element }) {
  const hovered = signal(false);
  return (
    <View
      class="min-h-8 flex-row items-center pl-2 pr-2"
      onMouseEnter={() => hovered.set(true)}
      onMouseLeave={() => hovered.set(false)}
    >
      <Pressable testID={props.testID} label={props.label} shape="fill" onPress={props.onToggle}>
        <Txt size="nav" tone="3" hoverTone="2" lines={1}>
          {props.label}
        </Txt>
        <If when={hovered() || !props.open}>
          <Chevron open={props.open} size={18} tone="4" hoverTone="2" />
        </If>
      </Pressable>
      <If when={props.trailing}>
        <IconGroup>{props.trailing}</IconGroup>
      </If>
    </View>
  );
}
