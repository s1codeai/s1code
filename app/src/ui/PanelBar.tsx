import { View, type JSX } from "nsh";
import { isNarrow } from "./layout";
import { Txt } from "./Txt";

export function PanelBar(props: { children?: JSX.Element; testID?: string }) {
  return (
    <View
      testID={props.testID}
      class="shrink-0 flex-row items-center gap-1 border-b border-line-1 px-2"
      classList={{ "h-10": !isNarrow(), "h-11": isNarrow() }}
    >
      {props.children}
    </View>
  );
}

export function PanelNote(props: { text: string; testID?: string; centered?: boolean; children?: JSX.Element }) {
  return (
    <View class={props.centered ? "items-center p-6" : "p-3"}>
      <Txt size="small" tone="3" testID={props.testID}>
        {props.text}
      </Txt>
      {props.children}
    </View>
  );
}
