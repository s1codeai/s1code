import { View, type JSX } from "nsh";
import { isNarrow } from "./layout";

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
