import { Canvas, signal, token, View } from "nsh";
import { clamp } from "../lib/collections";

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
  };
}

export function Swatch(props: { tone: BarTone }) {
  const onTrack = () => props.tone === "buffer" || props.tone === "free";
  return (
    <View class="size-2.5 shrink-0 overflow-hidden rounded-(--radius-glyph)" classList={{ "bg-surface-3": onTrack() }}>
      <View class="size-full" classList={toneClass(props.tone)} />
    </View>
  );
}

export function StackedBar(props: { segments: BarSegment[]; testID?: string }) {
  const width = signal(0);
  return (
    <View testID={props.testID} class="relative w-full overflow-hidden rounded-full bg-surface-3"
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

export function LevelBar(props: { share: number; status?: boolean; testID?: string }) {
  const share = () => clamp(props.share, 0, 1);
  return (
    <View testID={props.testID} class="h-1 w-full overflow-hidden rounded-full bg-surface-3">
      <View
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

const gaugeStart = Math.PI * 0.75;
const gaugeSweep = Math.PI * 1.5;

export type GaugeLevel = "base" | "warning" | "destructive";

export function fillLevel(share: number | null): GaugeLevel {
  if (share === null || share <= 0.8) return "base";
  return share > 0.9 ? "destructive" : "warning";
}

export function drainLevel(share: number | null): GaugeLevel {
  if (share === null || share >= 0.2) return "base";
  return share < 0.1 ? "destructive" : "warning";
}

export type GaugeBase = "fg-1" | "fg-2" | "fg-3";

function levelColor(level: GaugeLevel, base: GaugeBase) {
  return level === "base" ? token(base) : token(level);
}

export function GaugeArc(props: { share: number | null; level: GaugeLevel; base: GaugeBase; thickness: number; inset?: number }) {
  const end = () => gaugeStart + gaugeSweep * clamp(props.share ?? 0, 0, 1);
  return (
    <Canvas
      class="pointer-events-none absolute inset-0"
      draw={(cx, size) => {
        const center = Math.min(size.width, size.height) / 2;
        const radius = center - (props.inset ?? 0) - props.thickness / 2;
        if (radius <= 1) return;
        cx.lineWidth = props.thickness;
        cx.lineCap = "round";
        cx.strokeStyle = token("surface-4");
        cx.beginPath();
        cx.arc(size.width / 2, size.height / 2, radius, gaugeStart, gaugeStart + gaugeSweep);
        cx.stroke();
        if (props.share === null || props.share <= 0) return;
        cx.strokeStyle = levelColor(props.level, props.base);
        cx.beginPath();
        cx.arc(size.width / 2, size.height / 2, radius, gaugeStart, end());
        cx.stroke();
      }}
    />
  );
}

export function GaugeRing(props: { share: number | null; level: GaugeLevel }) {
  return (
    <View class="relative size-4 shrink-0">
      <GaugeArc share={props.share} level={props.level} base="fg-2" thickness={2} inset={1} />
    </View>
  );
}

export function MeterGlyph(props: { used: number | null; left: number | null; base: GaugeBase }) {
  return (
    <View class="relative size-[18px]">
      <GaugeArc share={props.used} level={fillLevel(props.used)} base={props.base} thickness={2} />
      <If when={props.left !== null}>
        <GaugeArc share={props.left} level={drainLevel(props.left)} base={props.base} thickness={1.75} inset={4} />
      </If>
    </View>
  );
}
