import { keymap, View } from "nsh";
import { Txt } from "./Txt";

function label(keys: string): string {
  try {
    return keymap.label(keys);
  } catch {
    return keys;
  }
}

export function Kbd(props: { keys: string; testID?: string }) {
  return (
    <View testID={props.testID} class="h-5 min-w-5 shrink-0 items-center justify-center rounded-[5px] border border-line-2 bg-raised px-1.5">
      <Txt size="small" tone="2" tabular>
        {label(props.keys)}
      </Txt>
    </View>
  );
}
