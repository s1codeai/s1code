import { View } from "nsh";
import { clamp } from "../lib/collections";
import { glide } from "./motion";

export type BarTone = "chart1" | "chart2" | "chart3" | "chart4" | "muted" | "buffer" | "free";

export type BarSegment = { key: string; tone: BarTone; share: number };

function toneClass(tone: BarTone): Record<string, boolean> {
  return {
    "bg-chart-1": tone === "chart1",
    "bg-chart-2": tone === "chart2",
    "bg-chart-3": tone === "chart3",
    "bg-chart-4": tone === "chart4",
    "bg-fg-4": tone === "muted",
    "bg-surface-4": tone === "buffer",
    "bg-surface-2": tone === "free",
  };
}

export function Swatch(props: { tone: BarTone }) {
  return <View class="size-2.5 shrink-0 rounded-[3px]" classList={toneClass(props.tone)} />;
}

export function StackedBar(props: { segments: BarSegment[]; testID?: string }) {
  const bar = glide(() => props.segments.map((segment) => `${segment.key}:${segment.share}`).join(" "), undefined, "smooth");
  return (
    <View ref={bar} testID={props.testID} class="h-1.5 w-full flex-row gap-0.5 overflow-hidden rounded-full bg-surface-3">
      <Each of={props.segments.filter((segment) => segment.share > 0)} key={(segment) => segment.key}>
        {(segment) => (
          <View
            class="h-full shrink-0 rounded-full"
            classList={toneClass(segment().tone)}
            style={{ width: `${Math.max(1.5, segment().share * 100)}%` }}
          />
        )}
      </Each>
    </View>
  );
}

export function MeterBar(props: { share: number; testID?: string }) {
  const share = () => clamp(props.share, 0, 1);
  const fill = glide(share, undefined, "smooth");
  return (
    <View testID={props.testID} class="h-1.5 w-12 shrink-0 overflow-hidden rounded-full bg-surface-3">
      <View
        ref={fill}
        class="h-full rounded-full"
        classList={{ "bg-focus": share() < 0.8, "bg-warning": share() >= 0.8 && share() < 0.9, "bg-destructive": share() >= 0.9 }}
        style={{ width: `${Math.max(4, share() * 100)}%` }}
      />
    </View>
  );
}

export function LevelBar(props: { share: number; status?: boolean; testID?: string }) {
  const share = () => clamp(props.share, 0, 1);
  const fill = glide(share, undefined, "smooth");
  return (
    <View testID={props.testID} class="h-1 w-full overflow-hidden rounded-full bg-surface-3">
      <View
        ref={fill}
        class="h-full rounded-full"
        classList={{
          "bg-fg-3": !props.status || share() <= 0.8,
          "bg-warning": props.status === true && share() > 0.8 && share() <= 0.9,
          "bg-destructive": props.status === true && share() > 0.9,
        }}
        style={{ width: `${share() * 100}%` }}
      />
    </View>
  );
}
