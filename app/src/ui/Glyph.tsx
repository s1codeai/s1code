import { View } from "nsh";

export type GlyphKind = "idle" | "spin" | "plan" | "matrix" | "warning" | "hollow" | "ring" | "focus" | "destructive" | "success";

const cells = [0, 1, 2, 3, 4, 5, 6, 7, 8];

function Matrix() {
  return (
    <View class="size-[10px] flex-row flex-wrap gap-0.5">
      <Each of={cells}>
        {(cell) => (
          <View
            class="size-0.5 rounded-full bg-fg-2"
            style={{ animationName: "pulse", animationDuration: 1400, animationDelay: ((cell() % 3) + Math.floor(cell() / 3)) * 175 }}
          />
        )}
      </Each>
    </View>
  );
}

export function Glyph(props: { kind: GlyphKind; label?: string; testID?: string }) {
  return (
    <View testID={props.testID} accessibilityLabel={props.label} class="size-3.5 shrink-0 items-center justify-center">
      <If
        when={props.kind === "matrix"}
        else={
          <View
            classList={{
              "size-2 rounded-sm bg-focus": props.kind === "plan",
              "size-1.5 rounded-full bg-dot": props.kind === "idle",
              "size-[10px] rounded-full border-[1.5px] border-line-2 border-t-fg-2 animate-spin": props.kind === "spin",
              "size-1.5 rounded-full bg-warning": props.kind === "warning",
              "size-2 rounded-full border-[1.5px] border-fg-3": props.kind === "hollow",
              "size-1.5 rounded-full border border-fg-4": props.kind === "ring",
              "size-1.5 rounded-full bg-focus opacity-90 group-hover:opacity-100": props.kind === "focus",
              "size-1.5 rounded-full bg-destructive": props.kind === "destructive",
              "size-1.5 rounded-full bg-success": props.kind === "success",
            }}
          />
        }
      >
        <Matrix />
      </If>
    </View>
  );
}
