import { computed, signal, untracked, View, type JSX, type ViewRef } from "nsh";
import { IconGroup } from "../../ui/IconGroup";
import { Chevron, glide, moving, Reveal } from "../../ui/motion";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { threadKey } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { recentInput, rowsMayMove } from "./shiftGuard";

export function SectionHeader(props: { label: string; open: boolean; testID: string; onToggle: () => void; trailing?: JSX.Element }) {
  const hovered = signal(false);
  return (
    <View
      class="min-h-8 flex-row items-center pl-2 pr-2"
      onMouseEnter={() => hovered.set(true)}
      onMouseLeave={() => hovered.set(false)}
    >
      <Pressable testID={props.testID} label={props.label} shape="fill" expanded={props.open} onPress={props.onToggle}>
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

export const MAX_ANIMATED_ROWS = 40;
export type ThreadEntry = { item: ThreadView; arriving: boolean };

export function threadRows(source: () => ThreadView[], bulk?: () => boolean) {
  let previous = new Set<string>();
  let expanded = false;
  const entries = computed(() => {
    const items = source();
    const next = new Set(items.map(threadKey));
    const large = bulk?.() === true;
    const animate = previous.size > 0 && large === expanded && untracked(moving) && recentInput()
      && Math.abs(previous.size - next.size) <= MAX_ANIMATED_ROWS;
    const rows = items.map((item) => ({ item, arriving: animate && !previous.has(threadKey(item)) }));
    previous = next;
    expanded = large;
    return { rows, animate, keys: [...next].join("\n") };
  });
  const flow = glide(() => entries().keys, undefined, () => entries().animate ? 140 : false);
  return { rows: () => entries().rows, flow };
}

export function SectionBody(props: { open: boolean; count: number; spaceAfter?: boolean; flow?: (view: ViewRef) => void; children: JSX.Element }) {
  return (
    <Reveal open={props.open} animate={props.count <= MAX_ANIMATED_ROWS} class="-mx-1" content={
      <View
        ref={props.flow}
        class="w-full gap-0.5 px-1 pt-0.5"
        classList={{ "pb-2.5": props.spaceAfter === true }}
        onLayout={rowsMayMove}
      >
        {props.children}
      </View>
    } />
  );
}
