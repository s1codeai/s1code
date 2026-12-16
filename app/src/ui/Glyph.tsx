import { View } from "nsh";
import { motionEnabled, Spinner } from "./motion";
import { breath } from "./Txt";

export type GlyphKind = "idle" | "spin" | "warning" | "ring" | "focus" | "fresh" | "destructive" | "success";

const dots: Record<Exclude<GlyphKind, "spin">, string> = {
  idle: "size-1.5 rounded-full bg-dot",
  warning: "size-1.5 rounded-full bg-warning",
  ring: "size-1.5 rounded-full border border-fg-4",
  focus: "size-1.5 rounded-full bg-focus opacity-90 group-hover:opacity-100",
  fresh: "size-1.5 rounded-full bg-fresh",
  destructive: "size-1.5 rounded-full bg-destructive",
  success: "size-1.5 rounded-full bg-success",
};

const halos: Record<Exclude<GlyphKind, "spin">, string> = {
  idle: "bg-dot/25",
  warning: "bg-warning/25",
  ring: "bg-fg-4/25",
  focus: "bg-focus/25",
  fresh: "bg-fresh/25",
  destructive: "bg-destructive/25",
  success: "bg-success/25",
};

export function Glyph(props: { kind: GlyphKind; pulse?: boolean; label?: string; testID?: string }) {
  return (
    <If when={props.kind !== "spin" ? props.kind : undefined} else={<Spinner label={props.label} testID={props.testID} />}>
      {(kind) => (
        <View testID={props.testID} accessibilityLabel={props.label} class="size-3.5 shrink-0 items-center justify-center">
          <If when={props.pulse === true} else={<View class={dots[kind()]} />}>
            <View class={`size-3 items-center justify-center rounded-full ${halos[kind()]}`} style={motionEnabled() ? breath : undefined}>
              <View class={dots[kind()]} />
            </View>
          </If>
        </View>
      )}
    </If>
  );
}
