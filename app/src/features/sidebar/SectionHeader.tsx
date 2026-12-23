import { computed, signal, untracked, View, type JSX, type ViewRef } from "nsh";
import { ControlRow } from "../../ui/ControlRow";
import { Chevron, FoldCount, glide, HoverFade, moving, Reveal } from "../../ui/motion";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { recentInput, rowsMayMove } from "./shiftGuard";

export function SectionHeader(props: { label: string; open: boolean; count: number; testID: string; onToggle: () => void; trailing?: JSX.Element }) {
  const hovered = signal(false);
  const focused = signal(false);
  return (
    <View
      class="min-h-8 flex-row items-center pl-1 pr-1.5"
      onMouseEnter={() => hovered.set(true)}
      onMouseLeave={() => hovered.set(false)}
      onFocusIn={() => focused.set(true)}
      onFocusOut={() => focused.set(false)}
    >
      <Pressable testID={props.testID} label={props.label} shape="header" expanded={props.open} onPress={props.onToggle}>
        <Txt size="nav" tone="3" hoverTone="2" lines={1}>
          {props.label}
        </Txt>
        <FoldCount open={props.open} class="pl-1">
          <Txt testID={`${props.testID}-count`} size="nav" tone="4" lines={1} tabular>{String(props.count)}</Txt>
        </FoldCount>
        <HoverFade testID={`${props.testID}-chevron`} shown={hovered() || focused()} class="pl-1">
          <Chevron open={props.open} size={18} tone="4" hoverTone="2" />
        </HoverFade>
      </Pressable>
      <If when={props.trailing}>
        <ControlRow height={24} place="end">{props.trailing}</ControlRow>
      </If>
    </View>
  );
}

export const MAX_ANIMATED_ROWS = 40;
export type ThreadEntry<T> = { item: T; arriving: boolean };

export function threadRows<T>(source: () => T[], key: (item: T) => string, bulk?: () => boolean) {
  let previous = new Map<string, ThreadEntry<T>>();
  let rows: ThreadEntry<T>[] = [];
  let expanded = false;
  const entries = computed(() => {
    const items = source();
    const next = new Map<string, ThreadEntry<T>>();
    const large = bulk?.() === true;
    const animate = previous.size > 0 && large === expanded && untracked(moving) && recentInput()
      && Math.abs(previous.size - items.length) <= MAX_ANIMATED_ROWS;
    let changed = items.length !== rows.length;
    const fresh = items.map((item, index) => {
      const id = key(item);
      const existing = previous.get(id);
      const arriving = animate && !existing;
      const row = existing && existing.item === item && existing.arriving === arriving ? existing : { item, arriving };
      next.set(id, row);
      changed ||= row !== rows[index];
      return row;
    });
    if (changed) rows = fresh;
    previous = next;
    expanded = large;
    return { rows, animate, keys: [...next.keys()].join("\n") };
  });
  const flow = glide(() => entries().keys, undefined, () => entries().animate ? 140 : false);
  return { rows: () => entries().rows, flow };
}

export function SectionBody(props: { open: boolean; count: number; still?: boolean; spaceAfter?: boolean; flow?: (view: ViewRef) => void; children: JSX.Element }) {
  return (
    <Reveal open={props.open} animate={!props.still && props.count <= MAX_ANIMATED_ROWS} class="-mx-1" content={
      <View class="w-full px-1" classList={{ "pb-2.5": props.spaceAfter === true }}>
        <View ref={props.flow} class="w-full gap-0.5 pt-0.5" onLayout={rowsMayMove}>
          {props.children}
        </View>
      </View>
    } />
  );
}
