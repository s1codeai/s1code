import { signal, View, type JSX } from "nsh";
import { ControlRow } from "../../../ui/ControlRow";
import { isNarrow } from "../../../ui/layout";
import { besideBox } from "../../../ui/styles";

export const besideRoom = 86;
const line = { start: 8, end: 7 };
const REST = 44;

const touched = signal<string | null>(null);

export const touch = (itemId: string) =>
  isNarrow() ? () => touched.update((current) => (current === itemId ? null : itemId)) : undefined;

export function Beside(props: { itemId: string; side: "start" | "end"; held?: boolean; testID: string; children: JSX.Element }) {
  const shown = () => props.held === true || touched() === props.itemId;
  return (
    <View class="absolute inset-y-0 justify-end" classList={{ "left-full": props.side === "end", "right-full": props.side === "start" }} style={{ width: besideRoom }}>
      <View testID={props.testID} class="sticky z-10 flex-row focus-within:opacity-100 group-hover:opacity-100"
        classList={{ "opacity-0": !shown(), [besideBox.start]: props.side === "start", [besideBox.end]: props.side === "end" }}
        style={{ bottom: REST - line[props.side], paddingBottom: line[props.side] }}>
        <ControlRow height={24}>{props.children}</ControlRow>
      </View>
    </View>
  );
}
