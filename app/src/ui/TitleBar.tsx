import { View, type JSX } from "nsh";
import { TitleBar as BaseTitleBar } from "nsh/base";

export function TitleBar(props: { children?: JSX.Element }) {
  return (
    <BaseTitleBar class="h-10 shrink-0">
      <View class="h-full w-full flex-1 flex-row items-center gap-1 px-2">{props.children}</View>
    </BaseTitleBar>
  );
}
