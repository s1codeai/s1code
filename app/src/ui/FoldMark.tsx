import { View, type JSX } from "nsh";
import { Icon } from "./Icon";
import { turn } from "./motion";

export const foldRow = "group/fold";
export const foldAtRest = "group-hover/fold:opacity-0 group-focus-within/fold:opacity-0";
export const foldOnHover = "absolute inset-0 items-center justify-center opacity-0 group-hover/fold:opacity-100 group-focus-within/fold:opacity-100";

export function FoldMark(props: { open: boolean; children: JSX.Element }) {
  return (
    <View class="relative size-4 shrink-0 items-center justify-center">
      <View class={foldAtRest}>{props.children}</View>
      <View class={foldOnHover}>
        <View class={turn} classList={{ "rotate-90": props.open }}><Icon name="chevron-right" size={16} tone="3" hoverTone="1" /></View>
      </View>
    </View>
  );
}
