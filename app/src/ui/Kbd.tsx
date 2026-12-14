import { View } from "nsh";
import { keyParts } from "./keys";
import { Txt } from "./Txt";

export function Kbd(props: { keys: string; tone?: "default" | "on-ink"; testID?: string }) {
  return (
    <View testID={props.testID} class="shrink-0 flex-row items-center gap-0.5">
      <Each of={keyParts(props.keys)}>
        {(part) => (
          <View class="h-4 min-w-4 items-center justify-center rounded-(--radius-glyph) px-[3px]"
            classList={{ "bg-kbd": props.tone !== "on-ink", "bg-on-ink/15": props.tone === "on-ink" }}>
            <View classList={{ "-translate-y-[3px]": part() === "," || part() === ".", "-translate-y-px": /^[\x20-\x7e]+$/.test(part()) && part() !== "," && part() !== "." }}>
              <Txt size="kbd" tone={props.tone === "on-ink" ? "on-ink" : "2"}>{part()}</Txt>
            </View>
          </View>
        )}
      </Each>
    </View>
  );
}
