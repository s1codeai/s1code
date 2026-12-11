import { View } from "nsh";
import { Spinner } from "./motion";

export type GlyphKind = "idle" | "spin" | "plan" | "warning" | "ring" | "focus" | "destructive" | "success";

const dots: Record<Exclude<GlyphKind, "spin">, string> = {
  plan: "size-2 rounded-sm bg-focus",
  idle: "size-1.5 rounded-full bg-dot",
  warning: "size-1.5 rounded-full bg-warning",
  ring: "size-1.5 rounded-full border border-fg-4",
  focus: "size-1.5 rounded-full bg-focus opacity-90 group-hover:opacity-100",
  destructive: "size-1.5 rounded-full bg-destructive",
  success: "size-1.5 rounded-full bg-success",
};

export function Glyph(props: { kind: GlyphKind; label?: string; testID?: string }) {
  return (
    <If when={props.kind !== "spin" ? props.kind : undefined} else={<Spinner label={props.label} testID={props.testID} />}>
      {(kind) => (
        <View testID={props.testID} accessibilityLabel={props.label} class="size-3.5 shrink-0 items-center justify-center">
          <View class={dots[kind()]} />
        </View>
      )}
    </If>
  );
}
