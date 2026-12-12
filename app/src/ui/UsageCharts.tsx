import { computed, signal, token, View } from "nsh";
import { Area, Cell, Grid, Plot, PlotAxis } from "nsh/base/plot";
import { Txt } from "./Txt";
import { hoverWidth } from "./layout";
import { focusRing, hintSurface } from "./styles";
import { glide } from "./motion";

const agentColors = {
  claude: "usage-agent-claude",
  codex: "usage-agent-codex",
  agy: "usage-agent-gemini",
  other: "usage-agent-other",
} as const;

const agentFills = {
  claude: "fill-usage-agent-claude/32",
  codex: "fill-usage-agent-codex/32",
  agy: "fill-usage-agent-gemini/32",
  other: "fill-usage-agent-other/32",
} as const;

export type UsageHue = keyof typeof agentColors;
export type UsagePaint = { hue: UsageHue; tint?: number };
export type TrendSeries = UsagePaint & { id: string; label: string };
export type ChartReading = { label: string; detail: string };
export type TrendPoint = ChartReading & { tick: string; value: number; series: { start: number; end: number; detail: string }[] };

const tintOpacities = [1, 0.72, 0.5, 0.85];

function opacity(tint: number | undefined): number {
  return tint === undefined ? 1 : tintOpacities[tint % tintOpacities.length] ?? 1;
}

export function UsageDot(props: UsagePaint) {
  return <View class="size-2 shrink-0 rounded-full" style={{ backgroundColor: token(agentColors[props.hue]), opacity: opacity(props.tint) }} />;
}

export function UsageShare(props: UsagePaint & { share: number; model?: boolean }) {
  const fill = glide(() => props.share, undefined, "smooth");
  return (
    <View class="w-full overflow-hidden rounded-full bg-line-1" classList={{ "h-0.5": props.model, "h-1": !props.model }}>
      <View ref={fill} class="h-full rounded-full" style={{ width: `${props.share * 100}%`, backgroundColor: token(agentColors[props.hue]), opacity: opacity(props.tint) }} />
    </View>
  );
}

function ChartLegend(props: { series: TrendSeries[] }) {
  return (
    <View class="flex-row flex-wrap gap-x-3 gap-y-1">
      <Each of={props.series} key={(series) => series.id}>
        {(series) => (
          <View class="flex-row items-center gap-1.5">
            <UsageDot hue={series().hue} tint={series().tint} />
            <Txt size="small" tone="2">{series().label}</Txt>
          </View>
        )}
      </Each>
    </View>
  );
}

const plotMotion = {
  enter: { duration: 100, easing: "easeOut" },
  exit: { duration: 80, easing: "easeIn" },
} as const;

function PlotReading(props: { reading?: ChartReading; point?: TrendPoint; series?: TrendSeries[]; totalLabel?: string }) {
  const reading = () => props.point ?? props.reading;
  const rows = computed(() => {
    const point = props.point;
    const series = props.series ?? [];
    if (!point || series.length === 0) return [];
    const active = series
      .map((item, index) => {
        const entry = point.series[index];
        return { item, delta: entry ? entry.end - entry.start : 0, detail: entry?.detail ?? "" };
      })
      .filter((row) => row.delta > 0);
    if (active.length <= 5) return active;
    return [...active].sort((a, b) => b.delta - a.delta).slice(0, 5);
  });
  const showTotal = () => Boolean(props.point) && (rows().length === 0 || (props.series?.length ?? 0) > 1);
  return (
    <View class={`min-w-[148px] gap-0.5 rounded-lg ${hintSurface} px-2.5 py-1.5`} style={{ maxWidth: hoverWidth() }} testID="usage-chart-reading">
      <Txt size="small" weight="medium">{reading()?.label ?? ""}</Txt>
      <If when={props.point} else={<Txt size="small" tone="2" tabular>{reading()?.detail ?? ""}</Txt>}>
        <Each of={rows()} key={(row) => row.item.id}>
          {(row) => (
            <View class="flex-row items-start gap-3">
              <View class="min-w-0 flex-1 flex-row items-start gap-1.5">
                <View class="h-[18px] justify-center"><UsageDot hue={row().item.hue} tint={row().item.tint} /></View>
                <Txt size="small" grow>{row().item.label}</Txt>
              </View>
              <Txt size="small" tone="2" tabular>{row().detail}</Txt>
            </View>
          )}
        </Each>
        <If when={showTotal()}>
          <If
            when={rows().length > 0 && props.totalLabel}
            else={<Txt size="small" tone="2" tabular>{props.point?.detail ?? ""}</Txt>}
          >
            <View class="mt-0.5 flex-row items-start gap-3 border-t border-line-1 pt-1">
              <Txt size="small" tone="3" grow>{props.totalLabel}</Txt>
              <Txt size="small" weight="medium" tabular>{props.point?.detail ?? ""}</Txt>
            </View>
          </If>
        </If>
      </If>
    </View>
  );
}

export function AreaTrend(props: { points: TrendPoint[]; series: TrendSeries[]; label: string; totalLabel: string; testID?: string; formatTick: (value: number) => string }) {
  const hovered = signal<number | null>(null);
  const shown = signal<number | null>(null);
  const reading = () => props.points[hovered() ?? -1];
  const tipPoint = () => props.points[(hovered() ?? shown()) ?? -1];
  const ceiling = computed(() => {
    const peak = Math.max(0, ...props.points.map((point) => point.value));
    if (!peak) return 1;
    const power = 10 ** Math.ceil(Math.log10(peak));
    return ([0.2, 0.4, 0.6, 0.8, 1].find((step) => step * power >= peak) ?? 1) * power;
  });
  const ticks = () => [0, ceiling() / 2, ceiling()];
  const access = () => {
    const point = reading();
    if (!point) return null;
    return [point.label, ...props.series.map((series, i) => `${series.label} ${point.series[i]?.detail ?? ""}`), `${props.totalLabel} ${point.detail}`].join(" · ");
  };
  return (
    <View class="gap-1.5">
      <View class="pl-[52px] pr-4 pt-2 pb-5">
        <Plot<TrendPoint>
          testID={props.testID}
          class={`h-[176px] w-full cursor-crosshair rounded-sm ${focusRing}`}
          data={props.points}
          y="value"
          yScale={{ type: "linear", domain: [0, ceiling()] }}
          motion={plotMotion}
          accessibilityLabel={props.label}
          accessibilityValue={{ text: access() }}
          crossLineClass="w-px bg-line-2"
          onHoverChange={({ index }) => {
            hovered.set(index);
            if (index !== null) shown.set(index);
          }}
          tooltipContent={<PlotReading point={tipPoint()} series={props.series} totalLabel={props.totalLabel} />}
          tooltipOffset={4}
        >
          <Grid y={ticks()} class="stroke-line-1" />
          <Each of={props.series} key={(series) => series.id}>
            {(series, index) => (
              <Area<TrendPoint>
                curve="linear"
                y0={(point) => point.series[index()]?.start ?? 0}
                y1={(point) => point.series[index()]?.end ?? 0}
                class={agentFills[series().hue]}
                style={{ stroke: token(agentColors[series().hue]), strokeWidth: 1.5, opacity: opacity(series().tint) }}
                hoverDotClass="size-2 rounded-full border border-raised"
                hoverDotStyle={{ backgroundColor: token(agentColors[series().hue]) }}
              />
            )}
          </Each>
          <PlotAxis placement="left" tickValues={ticks()} format={props.formatTick} labelClass="pr-2 text-[11px] text-fg-3 tabular-nums" />
          <PlotAxis placement="bottom" ticks={3} format={(index) => props.points[index]?.tick ?? ""} labelClass="pt-1.5 text-[11px] text-fg-3 tabular-nums" />
        </Plot>
      </View>
      <ChartLegend series={props.series} />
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
}) {
  const width = signal(760);
  const hovered = signal<number | null>(null);
  const shown = signal<number | null>(null);
  const plotWidth = () => Math.max(14, width() - 32);
  const weeks = () => Math.min(props.weeks, Math.floor(plotWidth() / 14));
  const first = () => props.weeks - weeks();
  const cells = computed(() => props.cells.filter((cell) => cell.week >= first()));
  const reading = () => cells()[hovered() ?? -1];
  const tipReading = () => cells()[(hovered() ?? shown()) ?? -1];
  const columns = () => Array.from({ length: weeks() }, (_, week) => String(first() + week));
  const rows = ["0", "1", "2", "3", "4", "5", "6"];
  const labels = computed(() => {
    const visible: CalendarTick[] = [];
    const step = plotWidth() / weeks();
    for (const month of props.months) {
      const last = visible.at(-1);
      if (month.week >= first() && (!last || (month.week - last.week) * step >= 36)) visible.push(month);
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
      <View class="pl-8 pt-5">
        <Plot<CalendarCell>
          testID={props.testID}
          class={`w-full cursor-pointer rounded-sm ${focusRing}`}
          style={{ height: plotWidth() * 7 / weeks() }}
          data={cells()}
          xScale={{ type: "band", domain: columns(), paddingInner: 0.2 }}
          yScale={{ type: "band", domain: rows, paddingInner: 0.2 }}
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
            x={(cell) => String(cell.week)}
            y={(cell) => String(cell.weekday)}
            color={(cell) => String(cell.value)}
            cornerRadii={2}
            hoverCellClass="rounded-[2px] border border-fg-1"
          />
          <PlotAxis placement="top" tickValues={labels().map((tick) => tick.week - first())} format={(_, i) => labels()[i]?.label ?? ""} labelClass="pb-1.5 text-[11px] text-fg-3 tabular-nums" />
          <PlotAxis placement="left" tickValues={[0, 2, 4]} format={(day) => props.weekdays[day] ?? ""} labelClass="pr-1.5 text-[10px] text-fg-3" />
        </Plot>
      </View>
      <View class="flex-row items-center justify-end gap-1.5">
        <Txt size="kbd" tone="3">{props.less}</Txt>
        <View class="flex-row gap-1">
          <Each of={shades}>{(shade) => <View class="size-2.5 rounded-[2px] border border-line-1" style={{ backgroundColor: token(shade()) }} />}</Each>
        </View>
        <Txt size="kbd" tone="3">{props.more}</Txt>
      </View>
    </View>
  );
}

export type BarSegment = { label: string; value: number; detail: string };
const segmentShades = ["fg-3", "line-2", "fg-4", "fg-1"] as const;
const segmentShade = (index: number) => token(segmentShades[index % segmentShades.length] ?? "fg-3");

export function StackedBar(props: { segments: BarSegment[]; label: string }) {
  return (
    <View class="gap-2.5">
      <View accessibilityLabel={props.label} class="h-2.5 flex-row overflow-hidden rounded-full bg-line-1">
        <Each of={props.segments.map((segment, index) => ({ ...segment, index })).filter((segment) => segment.value > 0)} key={(segment) => segment.label}>
          {(segment) => (
            <View class="min-w-[2px]" style={{ flexGrow: segment().value, flexBasis: 0, backgroundColor: segmentShade(segment().index) }} />
          )}
        </Each>
      </View>
      <View class="flex-row flex-wrap gap-x-4 gap-y-1">
        <Each of={props.segments} key={(segment) => segment.label}>
          {(segment, index) => (
            <View class="flex-row items-center gap-1.5">
              <View class="size-2 rounded-[2px] border border-line-1" style={{ backgroundColor: segmentShade(index()) }} />
              <Txt size="small" tone="3">{segment().label}</Txt>
              <Txt size="small" tabular>{segment().detail}</Txt>
            </View>
          )}
        </Each>
      </View>
    </View>
  );
}
