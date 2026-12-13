import { signal, View } from "nsh";
import { clamp } from "../lib/collections";
import { glide } from "./motion";

export type BarTone = "chart1" | "chart2" | "chart3" | "chart4" | "muted" | "buffer" | "free";

export type BarSegment = { key: string; tone: BarTone; share: number };

type Span = { key: string; tone: BarTone; start: number; end: number };

const barHeight = 6;
const segmentGap = 2;
const minSegmentWidth = 2;
const spanWidth = (span: Span) => span.end - span.start;

function mergeShortSpans(spans: Span[]): Span[] {
  const merged: Span[] = [];
  let pending: Span | undefined;
  for (const span of spans) {
    if (spanWidth(span) < segmentGap + minSegmentWidth) {
      pending = pending ? { ...pending, tone: "muted", end: span.end } : span;
      continue;
    }
    if (pending && spanWidth(pending) < minSegmentWidth) {
      merged.push({ ...span, start: pending.start });
    } else {
      if (pending) merged.push(pending);
      merged.push(span);
    }
    pending = undefined;
  }
  if (pending) {
    const previous = merged.at(-1);
    if (previous && spanWidth(pending) < minSegmentWidth) merged[merged.length - 1] = { ...previous, end: pending.end };
    else merged.push(pending);
  }
  return merged;
}

export function stackedBarGeometry(segments: BarSegment[], width: number) {
  const used: Span[] = [];
  const reserved: Span[] = [];
  let end = 0;
  for (const { key, tone, share } of segments) {
    if (share <= 0 || end >= width) continue;
    const start = end;
    end = Math.min(width, start + share * width);
    if (end <= start) continue;
    const band = tone === "buffer" || tone === "free" ? reserved : used;
    band.push({ key, tone, start, end });
  }
  return [...mergeShortSpans(used), ...mergeShortSpans(reserved)].map((span, index) => {
    const gap = index === 0 ? 0 : clamp(spanWidth(span) - minSegmentWidth, 0, segmentGap);
    const x = span.start + gap;
    const width = span.end - x;
    return { key: span.key, tone: span.tone, x, width, radius: Math.min(barHeight, width) / 2 };
  });
}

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
  const width = signal(0);
  const bar = glide(() => props.segments.map((segment) => `${segment.key}:${segment.share}`).join(" "), undefined, "smooth");
  return (
    <View ref={bar} testID={props.testID} class="relative w-full overflow-hidden rounded-full bg-surface-3"
      style={{ height: barHeight }} onLayout={(event) => width.set(event.bounds.size.width)}>
      <Each of={stackedBarGeometry(props.segments, width())} key={(segment) => segment.key}>
        {(segment) => (
          <View
            class="absolute top-0 h-full"
            classList={toneClass(segment().tone)}
            style={{ left: segment().x, width: segment().width, borderRadius: segment().radius }}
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
