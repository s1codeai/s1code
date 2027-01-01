import { signal, View, type JSX } from "nsh";
import { ControlRow } from "../../../ui/ControlRow";
import { isNarrow } from "../../../ui/layout";

const ROOM = 86;
const LAST_LINE = 8;
const REST = 44;

const touched = signal<string | null>(null);

export const touch = (itemId: () => string) => () => {
  if (isNarrow()) touched.update((current) => (current === itemId() ? null : itemId()));
};

export function Beside(props: { itemId: string; side: "start" | "end"; held?: boolean; testID: string; children: JSX.Element }) {
  const shown = () => props.held === true || touched() === props.itemId;
  return (
    <View class="shrink-0 justify-end self-stretch" style={{ width: ROOM }}>
      <View testID={props.testID} class="sticky z-10 flex-row focus-within:opacity-100 group-hover:opacity-100"
        classList={{ "opacity-0": !shown(), "justify-end pr-1.5": props.side === "start", "pl-1.5": props.side === "end" }}
        style={{ bottom: REST - LAST_LINE, paddingBottom: LAST_LINE }}>
        <ControlRow height={24}>{props.children}</ControlRow>
      </View>
    </View>
  );
}
