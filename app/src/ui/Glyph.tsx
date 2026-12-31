import { View } from "nsh";
import { haloPhase, motionEnabled, Spinner } from "./motion";

export type GlyphKind = "idle" | "spin" | "warning" | "ring" | "focus" | "fresh" | "destructive" | "success";

type DotKind = Exclude<GlyphKind, "spin">;

const dots: Record<DotKind, string> = {
  idle: "size-1.5 rounded-full bg-dot",
  warning: "size-1.5 rounded-full bg-warning",
  ring: "size-1.5 rounded-full border border-fg-4",
  focus: "size-1.5 rounded-full bg-focus opacity-90 group-hover:opacity-100",
  fresh: "size-1.5 rounded-full bg-fresh",
  destructive: "size-1.5 rounded-full bg-destructive",
  success: "size-1.5 rounded-full bg-success",
};

const halos: Record<DotKind, string> = {
  idle: "bg-dot",
  warning: "bg-warning",
  ring: "bg-fg-4",
  focus: "bg-focus",
  fresh: "bg-fresh",
  destructive: "bg-destructive",
  success: "bg-success",
};

function Halo(props: { kind: DotKind }) {
  const phase = haloPhase();
  const scale = phase.interpolate({ inputRange: [0, 0.5, 1], outputRange: [1, 2.34, 1], easing: "easeInOut" });
  const opacity = phase.interpolate({ inputRange: [0, 0.5, 1], outputRange: [0, 0.3, 0], easing: "easeInOut" });
  return <View class={`absolute left-1 top-1 size-1.5 rounded-full ${halos[props.kind]}`} style={{ opacity, transform: [{ scale }] }} />;
}

export function Glyph(props: { kind: GlyphKind; pulse?: boolean; label?: string; testID?: string }) {
  return (
    <If when={props.kind !== "spin" ? props.kind : undefined} else={<Spinner label={props.label} testID={props.testID} />}>
      {(kind) => (
        <View testID={props.testID} accessibilityLabel={props.label} class="size-3.5 shrink-0 items-center justify-center">
          <If when={props.pulse === true && motionEnabled()}>
            <Halo kind={kind()} />
          </If>
          <View class={dots[kind()]} />
        </View>
      )}
    </If>
  );
}
