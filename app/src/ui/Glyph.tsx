import { View } from "nsh";

export type GlyphKind = "idle" | "spin" | "warning" | "hollow" | "focus" | "destructive" | "success" | "plan";

export function Glyph(props: { kind: GlyphKind; testID?: string }) {
  return (
    <View testID={props.testID} class="size-[9px] shrink-0 items-center justify-center">
      <View
        classList={{
          "size-[5px] rounded-full bg-fg-4 opacity-60": props.kind === "idle",
          "size-[9px] rounded-full border-[1.5px] border-line-2 border-t-fg-1 animate-spin": props.kind === "spin",
          "size-[7px] rounded-full bg-warning": props.kind === "warning",
          "size-2 rounded-full border-[1.5px] border-fg-3": props.kind === "hollow",
          "size-[7px] rounded-full bg-focus": props.kind === "focus",
          "size-[7px] rounded-full bg-destructive": props.kind === "destructive",
          "size-1.5 rounded-full bg-success": props.kind === "success",
          "size-2 rounded-full border-[1.5px] border-focus": props.kind === "plan",
        }}
      />
    </View>
  );
}
