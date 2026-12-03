import { View, type JSX } from "nsh";
import { Txt } from "./Txt";

export function ReviewPanel(props: { title: string; trailing?: JSX.Element; children: JSX.Element; testID?: string; titleTestID?: string }) {
  return (
    <View testID={props.testID} class="w-full rounded-(--radius-files) border border-line-1 p-[5px]">
      <View class="min-h-7 flex-row items-center gap-2 px-[7px]">
        <Txt testID={props.titleTestID} tone="3" grow>{props.title}</Txt>
        {props.trailing}
      </View>
      {props.children}
    </View>
  );
}
