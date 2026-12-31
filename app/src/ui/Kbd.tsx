import { View, type JSX } from "nsh";
import { control, corner } from "./control";
import { keyParts } from "./keys";
import { Txt } from "./Txt";

export function Kbd(props: { keys: string; tone?: "default" | "on-ink"; testID?: string }) {
  return (
    <View testID={props.testID} class="shrink-0 flex-row items-center gap-0.5">
      <Each of={keyParts(props.keys)}>
        {(part) => (
          <View class={`h-4.5 min-w-4.5 items-center justify-center px-1 ${corner.glyph}`}
            classList={{ "bg-kbd": props.tone !== "on-ink", "bg-on-ink/15": props.tone === "on-ink" }}>
            <View classList={{ "-translate-y-[3px]": part() === "," || part() === "." }}>
              <Txt size="kbd" tone={props.tone === "on-ink" ? "on-ink" : "2"}>{part()}</Txt>
            </View>
          </View>
        )}
      </Each>
    </View>
  );
}

export function KeyCap(props: { lit: boolean; children: JSX.Element }) {
  return (
    <View class={`shrink-0 items-center justify-center ${control[24].square} ${control[24].corner}`} classList={{ "bg-kbd": props.lit }}>
      {props.children}
    </View>
  );
}
