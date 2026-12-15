import { signal, View, type JSX, type ViewRef } from "nsh";
import { IconGroup } from "../../ui/IconGroup";
import { Chevron, Reveal, rowReveal } from "../../ui/motion";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { rowsMayMove } from "./shiftGuard";

export function SectionHeader(props: { label: string; open: boolean; testID: string; onToggle: () => void; trailing?: JSX.Element }) {
  const hovered = signal(false);
  return (
    <View
      class="min-h-8 flex-row items-center pl-2 pr-2"
      onMouseEnter={() => hovered.set(true)}
      onMouseLeave={() => hovered.set(false)}
    >
      <Pressable testID={props.testID} label={props.label} shape="fill" onPress={props.onToggle}>
        <Txt size="nav" opticalCenter="label" tone="3" hoverTone="2" lines={1}>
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

export function SectionBody(props: { open: boolean; spaceAfter?: boolean; flow?: (view: ViewRef) => void; children: JSX.Element }) {
  const style = rowReveal(() => props.open);
  return (
    <Reveal open={props.open} animate class="-mx-1" content={
      <View
        ref={props.flow}
        class="w-full gap-0.5 px-1 pt-0.5"
        classList={{ "pb-2.5": props.spaceAfter === true }}
        style={style}
        onLayout={rowsMayMove}
      >
        {props.children}
      </View>
    } />
  );
}
