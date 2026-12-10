import { View } from "nsh";

export type GlyphKind = "idle" | "spin" | "plan" | "warning" | "ring" | "focus" | "destructive" | "success";

const dots: Record<GlyphKind, string> = {
  plan: "size-2 rounded-sm bg-focus",
  idle: "size-1.5 rounded-full bg-dot",
  spin: "size-[10px] rounded-full border-[1.5px] border-line-2 border-t-fg-2 animate-spin",
  warning: "size-1.5 rounded-full bg-warning",
  ring: "size-1.5 rounded-full border border-fg-4",
  focus: "size-1.5 rounded-full bg-focus opacity-90 group-hover:opacity-100",
  destructive: "size-1.5 rounded-full bg-destructive",
  success: "size-1.5 rounded-full bg-success",
};

export function Glyph(props: { kind: GlyphKind; label?: string; testID?: string }) {
  return (
    <View testID={props.testID} accessibilityLabel={props.label} class="size-3.5 shrink-0 items-center justify-center">
      <View class={dots[props.kind]} />
    </View>
  );
}
