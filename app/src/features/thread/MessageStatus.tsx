import { View, type JSX } from "nsh";
import { Shimmer } from "../../ui/motion";
import type { Tone } from "../../ui/styles";
import { Txt } from "../../ui/Txt";

export function MessageSlot(props: { children?: JSX.Element }) {
  return <View class="mt-1 min-h-6 w-full items-end">{props.children}</View>;
}

export function MessageStatus(props: { actions: boolean; testID?: string; children: JSX.Element }) {
  return (
    <View testID={props.testID} class="min-h-6 max-w-full flex-row flex-wrap items-center justify-end gap-1.5" classList={{ "-mr-2": props.actions }}>
      {props.children}
    </View>
  );
}

export function StageText(props: { live: boolean; text: string; tone?: Tone; testID?: string }) {
  return (
    <Shimmer active={props.live} value={props.text} class="min-w-0 shrink" glow={<Txt size="small" tone="1" lines={1} shrink>{props.text}</Txt>}>
      <Txt size="small" tone={props.tone ?? "3"} lines={1} shrink testID={props.testID}>{props.text}</Txt>
    </Shimmer>
  );
}
