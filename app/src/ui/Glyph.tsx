import { View } from "nsh";

export type GlyphKind = "idle" | "spin" | "plan" | "matrix" | "warning" | "ring" | "focus" | "destructive" | "success";

const dots: Record<Exclude<GlyphKind, "matrix">, string> = {
  plan: "size-2 rounded-sm bg-focus",
  idle: "size-1.5 rounded-full bg-dot",
  spin: "size-[10px] rounded-full border-[1.5px] border-line-2 border-t-fg-2 animate-spin",
  warning: "size-1.5 rounded-full bg-warning",
  ring: "size-1.5 rounded-full border border-fg-4",
  focus: "size-1.5 rounded-full bg-focus opacity-90 group-hover:opacity-100",
  destructive: "size-1.5 rounded-full bg-destructive",
  success: "size-1.5 rounded-full bg-success",
};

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
      <If when={props.kind === "matrix" ? undefined : props.kind} else={<Matrix />}>
        {(kind) => <View class={dots[kind()]} />}
      </If>
    </View>
  );
}
