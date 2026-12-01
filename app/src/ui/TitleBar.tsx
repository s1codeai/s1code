import { View, type JSX } from "nsh";
import { TitleBar as BaseTitleBar } from "nsh/base";
import { Txt } from "./Txt";

export function TitleBar(props: { children?: JSX.Element }) {
  return (
    <BaseTitleBar class="h-10 shrink-0">
      <View class="h-full w-full flex-1 flex-row items-center gap-1 px-2">{props.children}</View>
    </BaseTitleBar>
  );
}

export function TitleLabel(props: { text: string; testID?: string }) {
  return (
    <View class="h-[30px] min-w-0 shrink flex-row items-center rounded-lg border border-line-1 bg-surface-2 px-2.5">
      <Txt lines={1} shrink testID={props.testID}>
        {props.text}
      </Txt>
    </View>
  );
}
