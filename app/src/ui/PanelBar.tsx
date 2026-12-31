import { View, type JSX } from "nsh";
import type { RowHeight } from "./control";
import { ControlRow } from "./ControlRow";
import { isNarrow } from "./layout";
import { Txt } from "./Txt";

type PanelLead = "control" | "text" | "icon";

const LEAD_LINE = 24;
const END_LINE = 22;
const leads: Record<PanelLead, (height: RowHeight) => number> = {
  control: () => 8,
  text: () => 16,
  icon: (height) => LEAD_LINE - height / 2,
};

export function PanelBar(props: { lead?: PanelLead; height?: RowHeight; children?: JSX.Element; testID?: string }) {
  const height = () => props.height ?? 24;
  return (
    <View testID={props.testID} class="shrink-0 border-b border-line-1" classList={{ "h-10": !isNarrow(), "h-11": isNarrow() }}
      style={{ paddingLeft: leads[props.lead ?? "control"](height()), paddingRight: END_LINE - height() / 2 }}>
      <ControlRow height={height()} class="h-full w-full">{props.children}</ControlRow>
    </View>
  );
}

export function PanelNote(props: { text: string; testID?: string; centered?: boolean; children?: JSX.Element }) {
  return (
    <View class={props.centered ? "items-center gap-3 p-6" : "gap-2 p-4"}>
      <Txt size="small" tone="3" testID={props.testID}>
        {props.text}
      </Txt>
      {props.children}
    </View>
  );
}
