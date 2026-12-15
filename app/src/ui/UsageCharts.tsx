import { computed, reduceMotion, Scroll, signal, token, View, type ScrollRef } from "nsh";
import { Bar, Cell, Grid, Plot, PlotAxis } from "nsh/base/plot";
import { SkeletonTxt } from "./Skeleton";
import { Txt } from "./Txt";
import { hoverWidth, isWide } from "./layout";
import { focusRing, hintSurface } from "./styles";
import { animatedValue, ease, moving, ProgressRing } from "./motion";

const agentColors = {
  claude: "usage-agent-claude",
  codex: "usage-agent-codex",
  agy: "usage-agent-gemini",
  other: "usage-agent-other",
} as const;

const agentFills = {
  claude: "fill-usage-agent-claude",
  codex: "fill-usage-agent-codex",
  agy: "fill-usage-agent-gemini",
  other: "fill-usage-agent-other",
} as const;

export type UsageHue = keyof typeof agentColors;
export type UsagePaint = { hue: UsageHue; tint?: number };
export type TrendSeries = UsagePaint & { id: string; label: string };
export type ChartReading = { label: string; detail: string };
export type TrendPoint = ChartReading & { tick: string; value: number; series: { value: number; detail: string }[] };
type TrendRow = Record<string, number>;

const tintOpacities = [1, 0.72, 0.5, 0.85];

function opacity(tint: number | undefined): number {
  return tint === undefined ? 1 : tintOpacities[tint % tintOpacities.length] ?? 1;
}

export function UsageDot(props: UsagePaint) {
  return <View class="size-2 shrink-0 rounded-full" style={{ backgroundColor: token(agentColors[props.hue]), opacity: opacity(props.tint) }} />;
}

export function UsageDial(props: {
  hue: UsageHue;
  remaining: number | null;
  text: string;
  tone?: "warning" | "destructive";
}) {
  const hovered = signal(false);
  const scale = animatedValue(() => hovered() && !reduceMotion() ? 1.08 : 1, undefined, "lively");
  return (
    <View class="relative size-[54px] shrink-0 items-center justify-center" style={{ scale }}
      onMouseEnter={() => hovered.set(true)} onMouseLeave={() => hovered.set(false)}>
      <ProgressRing percent={props.remaining ?? 0} stroke={token(props.tone ?? agentColors[props.hue])}
        thickness={5} divisions={32} />
      <Txt size="small" weight="semibold" tone={props.tone ?? "1"} tabular>{props.text}</Txt>
    </View>
  );
}

const divisions = Array.from({ length: 19 }, (_, i) => (i + 1) * 5);

export function UsageShare(props: UsagePaint & { share: number; model?: boolean; limit?: boolean }) {
  return (
    <View class="relative w-full overflow-hidden bg-line-1" classList={{ "rounded-full": !props.limit, "h-0.5": props.model, "h-1": !props.model && !props.limit, "h-3 rounded-(--radius-glyph)": props.limit }}>
      <View class="h-full w-full" classList={{ "rounded-full": !props.limit, [`transition-transform ${ease.smooth}`]: moving() }}
        style={{ translate: `${(props.share - 1) * 100}% 0`, backgroundColor: token(agentColors[props.hue]), opacity: opacity(props.tint) }} />
      <If when={props.limit}>
        <Each of={divisions}>
          {(position) => <View class="absolute inset-y-0 w-0.5 bg-raised" style={{ left: `${position()}%` }} />}
        </Each>
      </If>
    </View>
  );
}

function ChartLegend(props: { series: TrendSeries[]; loading?: boolean; note?: string }) {
  return (
    <View class="flex-row flex-wrap gap-x-3 gap-y-1">
      <If when={props.loading}>
        <SkeletonTxt loading bar="w-20" size="small" />
        <SkeletonTxt loading bar="w-14" size="small" />
      </If>
      <Each of={props.series} key={(series) => series.id}>
        {(series) => (
          <View class="flex-row items-center gap-1.5">
            <UsageDot hue={series().hue} tint={series().tint} />
            <Txt size="small" tone="2">{series().label}</Txt>
          </View>
        )}
      </Each>
      <If when={props.note}>
        {(note) => <View class="ml-auto"><Txt size="small" tone="3">{note()}</Txt></View>}
      </If>
    </View>
  );
}

const plotMotion = {
  enter: { duration: 100, easing: "easeOut" },
  exit: { duration: 80, easing: "easeIn" },
} as const;

const tickRoom = 1 / 15;

function PlotReading(props: { reading?: ChartReading; point?: TrendPoint; series?: TrendSeries[]; totalLabel?: string }) {
  const reading = () => props.point ?? props.reading;
  const largest = computed(() => {
    const point = props.point;
    if (!point) return undefined;
    return props.series?.map((item, index) => {
      const entry = point.series[index];
      return { item, delta: entry?.value ?? 0, detail: entry?.detail ?? "" };
    }).filter((row) => row.delta > 0).sort((a, b) => b.delta - a.delta)[0];
  });
  const total = () => largest() && (props.series?.length ?? 0) > 1;
  return (
    <View class={`min-w-[148px] gap-0.5 rounded-(--radius-row) ${hintSurface} px-2.5 py-1.5`} style={{ maxWidth: hoverWidth() }} testID="usage-chart-reading">
      <View class="flex-row items-center gap-3">
        <Txt size="small" weight="medium" lines={1} shrink>{reading()?.label ?? ""}</Txt>
        <If when={total()}>
          <Txt size="small" tone="2" tabular lines={1}>{[props.totalLabel, reading()?.detail].join(" · ")}</Txt>
        </If>
      </View>
      <If when={largest()} else={<Txt size="small" tone="2" tabular lines={1}>{reading()?.detail ?? ""}</Txt>}>
        {(row) => (
          <View class="min-w-0 flex-row items-center gap-1.5">
            <UsageDot hue={row().item.hue} tint={row().item.tint} />
            <Txt size="small" lines={1} shrink>{row().item.label}</Txt>
            <Txt size="small" tone="2" tabular lines={1}>{row().detail}</Txt>
          </View>
        )}
      </If>
    </View>
  );
}

export function BarTrend(props: { points: TrendPoint[]; series: TrendSeries[]; loading?: boolean; label: string; note?: string; totalLabel: string; testID?: string; formatTick: (value: number) => string }) {
  const hovered = signal<number | null>(null);
  const shown = signal<number | null>(null);
  const reading = () => props.points[hovered() ?? -1];
  const tipPoint = () => props.points[(hovered() ?? shown()) ?? -1];
  const scale = computed(() => {
    const peak = Math.max(0, ...props.points.map((point) => point.value));
    if (!peak) return { top: 1, ticks: [0] };
    const power = 10 ** Math.floor(Math.log10(peak / 5));
    const step = ([1, 2, 2.5, 5, 10].find((unit) => unit * power * 5 >= peak) ?? 10) * power;
    const count = Math.ceil(peak / step);
    return { top: count * step, ticks: Array.from({ length: count + 1 }, (_, index) => index * step) };
  });
  const drawing = () => props.series.map((series) => series.id).join("\n");
  const lines = computed(() => scale().ticks.map((tick) => tick / scale().top));
  const rows = computed(() => props.points.map((point) => {
    const { top } = scale();
    const row: TrendRow = { total: point.value / top };
    point.series.forEach((entry, index) => { row[index] = entry.value / top; });
    return row;
  }));
  const tickLabel = computed(() => {
    const labels = props.loading ? [] : scale().ticks.map((tick) => props.formatTick(tick));
    return (_: number, index: number) => labels[index] ?? "\u00a0";
  });
  const dates = computed(() => {
    const last = props.points.length - 1;
    const capacity = last === 7 ? 8 : 7;
    const count = Math.min(isWide() ? capacity : 4, last + 1);
    return Array.from({ length: count }, (_, i) => Math.round(last * i / Math.max(1, count - 1)));
  });
  const access = () => {
    const point = reading();
    if (!point) return null;
    return [point.label, ...props.series.map((series, i) => `${series.label} ${point.series[i]?.detail ?? ""}`), `${props.totalLabel} ${point.detail}`].join(" · ");
  };
  return (
    <View class="gap-2.5">
      <View class="pl-[46px] pr-4 pt-2 pb-5" classList={{ "pointer-events-none": props.loading === true }}>
        <Each of={[drawing()]} key={(id) => id}>
          {() => (
            <Plot<TrendRow>
              testID={props.testID}
              class={`h-[136px] w-full cursor-crosshair rounded-(--radius-glyph) ${focusRing}`}
              data={rows()}
              y="total"
              xScale={{ type: "band", paddingInner: props.points.length <= 8 ? 0.4 : 0.2, paddingOuter: 0.25 }}
              yScale={{ type: "linear", domain: [-tickRoom, 1 + tickRoom] }}
              motion={plotMotion}
              accessibilityLabel={props.label}
              accessibilityValue={{ text: access() }}
              onHoverChange={({ index }) => {
                hovered.set(index);
                if (index !== null) shown.set(index);
              }}
              tooltipContent={<PlotReading point={tipPoint()} series={props.series} totalLabel={props.totalLabel} />}
              tooltipOffset={4}
            >
              <Grid y={lines()} class="stroke-line-1" />
              <Each of={props.series} key={(series) => series.id}>
                {(series, index) => (
                  <Bar<TrendRow>
                    stack="usage"
                    value={String(index())}
                    class={agentFills[series().hue]}
                    style={{ opacity: 0.84 * opacity(series().tint) }}
                    cornerRadii={props.points.length > 40 ? 0 : 2}
                    inactiveOpacity={0.45}
                  />
                )}
              </Each>
              <PlotAxis placement="left" tickValues={lines()} format={tickLabel()} labelClass="pr-2 text-[11px] text-fg-3 tabular-nums" />
              <PlotAxis placement="bottom" tickValues={dates()} format={(index) => props.points[index]?.tick ?? ""} labelClass="pt-1.5 text-[11px] text-fg-3 tabular-nums" />
            </Plot>
          )}
        </Each>
      </View>
      <ChartLegend series={props.series} loading={props.loading} note={props.note} />
    </View>
  );
}

const shades = ["usage-heat-0", "usage-heat-1", "usage-heat-2", "usage-heat-3", "usage-heat-4"] as const;
type Shade = (typeof shades)[number];

export type CalendarCell = ChartReading & { week: number; weekday: number; value: number };
export type CalendarTick = { week: number; label: string };

function paint(shade: Shade): string {
  return token(shade) as unknown as string;
}

export function CalendarGrid(props: {
  cells: CalendarCell[];
  testID?: string;
  weeks: number;
  months: CalendarTick[];
  weekdays: string[];
  label: string;
  less: string;
  more: string;
  total?: string;
}) {
  let scroll: ScrollRef | undefined;
  const width = signal(0);
  const hovered = signal<number | null>(null);
  const shown = signal<number | null>(null);
  const plotWidth = () => Math.max(props.weeks * (isWide() ? 9 : 11), width() - 32);
  const rowHeight = () => plotWidth() / props.weeks;
  const reading = () => props.cells[hovered() ?? -1];
  const tipReading = () => props.cells[(hovered() ?? shown()) ?? -1];
  const columns = () => Array.from({ length: props.weeks }, (_, week) => String(week));
  const rows = ["0", "1", "2", "3", "4", "5", "6"];
  const labels = computed(() => {
    const visible: CalendarTick[] = [];
    const step = plotWidth() / props.weeks;
    for (const month of props.months) {
      const last = visible.at(-1);
      if (!last || (month.week - last.week) * step >= 36) visible.push(month);
    }
    return visible;
  });
  return (
    <View class="gap-2" onLayout={({ bounds }) => {
      if (bounds.size.width !== width()) {
        width.set(bounds.size.width);
        hovered.set(null);
        shown.set(null);
      }
    }}>
      <View class="flex-row" classList={{ "pointer-events-none": props.total === undefined }}>
        <View class="w-8 pt-5">
          <Each of={props.weekdays}>
            {(label, index) => (
              <View class="justify-center" style={{ height: rowHeight() }}>
                <If when={index() % 2 === 0}><Txt size="kbd" tone="3" lines={1}>{label()}</Txt></If>
              </View>
            )}
          </Each>
        </View>
        <Scroll horizontal ref={(ref) => { scroll = ref; }} class="min-w-0 flex-1" scrollbar={false}
          style={{ height: 20 + rowHeight() * 7 }}>
          <View class="shrink-0 pt-5" style={{ width: plotWidth() }}
            onLayout={() => scroll?.scrollTo({ x: Math.max(0, plotWidth() + 32 - width()), animated: false })}>
            <Plot<CalendarCell>
              testID={props.testID}
              class={`w-full cursor-pointer rounded-(--radius-glyph) ${focusRing}`}
              style={{ height: rowHeight() * 7 }}
              data={props.cells}
              xScale={{ type: "band", domain: columns(), paddingInner: 0.16 }}
              yScale={{ type: "band", domain: rows, paddingInner: 0.16 }}
              colorScale={{ type: "ordinal", domain: shades.map((_, index) => String(index)), range: shades.map(paint) }}
              motion={plotMotion}
              accessibilityLabel={props.label}
              accessibilityValue={{ text: reading() ? `${reading()?.label} · ${reading()?.detail}` : null }}
              onHoverChange={({ index }) => {
                hovered.set(index);
                if (index !== null) shown.set(index);
              }}
              tooltipPlacement="pointer"
              tooltipOffset={5}
              tooltipContent={<PlotReading reading={tipReading()} />}
            >
              <Cell<CalendarCell>
                x="week"
                y="weekday"
                color="value"
                cornerRadii={2}
                hoverCellClass="rounded-(--radius-cell) border border-fg-1"
              />
              <PlotAxis placement="top" tickValues={labels().map((tick) => tick.week)} format={(_, i) => labels()[i]?.label ?? ""} labelClass="pb-1.5 text-[11px] text-fg-3 tabular-nums" />
            </Plot>
          </View>
        </Scroll>
      </View>
      <View class="flex-row flex-wrap items-center justify-between gap-2">
        <SkeletonTxt loading={props.total === undefined} bar="w-40" size="small" tone="3" tabular>{props.total}</SkeletonTxt>
        <View class="flex-row items-center gap-1.5">
          <Txt size="kbd" tone="3">{props.less}</Txt>
          <View class="flex-row gap-1">
            <Each of={shades}>{(shade) => <View class="size-2.5 rounded-(--radius-cell)" style={{ backgroundColor: token(shade()) }} />}</Each>
          </View>
          <Txt size="kbd" tone="3">{props.more}</Txt>
        </View>
      </View>
    </View>
  );
}

export type BarSegment = { label: string; value: number; detail?: string };
const segmentShades = ["fg-3", "line-2", "fg-4", "fg-1"] as const;
const segmentShade = (index: number) => token(segmentShades[index % segmentShades.length] ?? "fg-3");

export function StackedBar(props: { segments: BarSegment[]; label: string }) {
  return (
    <View class="gap-2">
      <View accessibilityLabel={props.label} class="h-1.5 flex-row overflow-hidden rounded-full bg-line-1">
        <Each of={props.segments.map((segment, index) => ({ ...segment, index })).filter((segment) => segment.value > 0)} key={(segment) => segment.label}>
          {(segment) => (
            <View class="min-w-[2px]" style={{ flexGrow: segment().value, flexBasis: 0, backgroundColor: segmentShade(segment().index) }} />
          )}
        </Each>
      </View>
      <View class="flex-row flex-wrap gap-y-1">
        <Each of={props.segments} key={(segment) => segment.label}>
          {(segment, index) => (
            <View class="flex-row items-center gap-1.5 pr-1" classList={{ "w-1/4": isWide(), "w-1/2": !isWide() }}>
              <View class="size-2 rounded-(--radius-cell) border border-line-1" style={{ backgroundColor: segmentShade(index()) }} />
              <Txt size="small" tone="3" shrink>{segment().label}</Txt>
              <SkeletonTxt loading={segment().detail === undefined} bar="w-10" size="small" tabular weight="medium">{segment().detail}</SkeletonTxt>
            </View>
          )}
        </Each>
      </View>
    </View>
  );
}
