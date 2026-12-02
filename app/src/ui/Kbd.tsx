import { View } from "nsh";
import { keyParts } from "./keys";
import { Txt } from "./Txt";

export function Kbd(props: { keys: string; testID?: string }) {
  return (
    <View testID={props.testID} class="shrink-0 flex-row items-center gap-0.5">
      <Each of={keyParts(props.keys)}>
        {(part) => (
          <View class="h-4 min-w-4 items-center justify-center rounded-(--radius-kbd) bg-kbd px-[3px]">
            <View classList={{ "-translate-y-[3px]": part() === "," || part() === ".", "-translate-y-px": /^[\x20-\x7e]+$/.test(part()) && part() !== "," && part() !== "." }}>
              <Txt size="kbd" tone="2">{part()}</Txt>
            </View>
          </View>
        )}
      </Each>
    </View>
  );
}
