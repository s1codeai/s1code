import { computed, platform, View } from "nsh";
import { t } from "nsh/i18n";
import { joinDots, memoryUse, storageSize } from "../../i18n/format";
import { machineLoadOpen } from "../../shared/layout";
import { troubleTip } from "../../shared/EnvIndicator";
import { hostLoad } from "../../store/hostLoad";
import { isInterrupted, LOCAL } from "../../store/session";
import type { HostLoadView, HostPressureLevel, ThreadView } from "../../store/types";
import { control, corner } from "../../ui/control";
import { Icon } from "../../ui/Icon";
import { Chevron, Reveal } from "../../ui/motion";
import { SkeletonBar } from "../../ui/Skeleton";
import { focusRing, rowHover, type Tone } from "../../ui/styles";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { SummaryBody, SummaryLabel, SummaryLine, SummaryPlacement } from "./DetailsParts";
import { percentText } from "./MeterSummary";
import { environmentLabel } from "./OpenInSummary";

type Part = "cpu" | "memory" | "disk";
type Reading = { part: Part; share: number; level: HostPressureLevel; value: string; brief: string };

const partLabels: Record<Part, () => string> = {
  cpu: () => t("tools.load.cpu"), memory: () => t("tools.load.memory"), disk: () => t("tools.load.disk"),
};
const explanations: Record<Part, () => string> = {
  cpu: () => t("host.cpuExplain"), memory: () => t("host.memoryExplain"), disk: () => t("host.diskFull"),
};
const levels: Record<HostPressureLevel, { rank: number; tone: Tone; fill: string }> = {
  none: { rank: 0, tone: "2", fill: "h-0.5 bg-fg-3" },
  elevated: { rank: 1, tone: "warning", fill: "h-1 bg-warning" },
  severe: { rank: 2, tone: "destructive", fill: "h-1 bg-destructive" },
};

export const awaitedParts = (local: boolean, os: string): Part[] => local && os === "windows" ? ["disk"] : ["cpu", "memory", "disk"];

export function readings(load: HostLoadView): Reading[] {
  const used = (space: { freeBytes: number; totalBytes: number }) => space.totalBytes > 0 ? 1 - space.freeBytes / space.totalBytes : 0;
  const { cpu, memory, disk } = load;
  const list: Reading[] = [];
  if (cpu) {
    const value = percentText(cpu.percent / 100);
    list.push({ part: "cpu", share: cpu.percent / 100, level: cpu.level, value, brief: t("tools.load.cpuBrief", { percent: value }) });
  }
  if (memory) {
    list.push({ part: "memory", share: used(memory), level: memory.level, value: memoryUse(memory.totalBytes - memory.freeBytes, memory.totalBytes),
      brief: t("tools.load.memoryBrief", { percent: percentText(used(memory)) }) });
  }
  if (disk) {
    const free = storageSize(disk.freeBytes);
    list.push({ part: "disk", share: used(disk), level: disk.level, value: t("host.diskBrief", { free }), brief: t("tools.load.diskBrief", { free }) });
  }
  return list;
}

export const strainedReading = (list: Reading[]) => list.reduce<Reading | undefined>((worst, reading) =>
  levels[reading.level].rank > (worst ? levels[worst.level].rank : 0) ? reading : worst, undefined);

function LoadLine(props: { reading: Reading }) {
  const look = () => levels[props.reading.level];
  const calm = () => props.reading.level === "none";
  return (
    <SummaryLine testID={`tools-load-${props.reading.part}`} label={joinDots([partLabels[props.reading.part](), props.reading.value])}
      tooltip={calm() ? undefined : <Tip label={explanations[props.reading.part]()} placement="left" />}>
      <SummaryLabel>{partLabels[props.reading.part]()}</SummaryLabel>
      <View class="h-1 w-9 shrink-0 justify-center">
        <View class="w-full overflow-hidden rounded-full bg-surface-3" classList={{ "h-0.5": calm(), "h-1": !calm() }}>
          <View class={`rounded-full ${look().fill}`} style={{ width: `${Math.round(props.reading.share * 100)}%` }} />
        </View>
      </View>
      <View class="w-19 shrink-0 items-end"><Txt size="small" tone={look().tone} lines={1} tabular>{props.reading.value}</Txt></View>
    </SummaryLine>
  );
}

export function MachineSection(props: { thread: ThreadView }) {
  const load = hostLoad(() => props.thread.envId);
  const list = computed(() => {
    const current = load();
    return current ? readings(current) : [];
  });
  const waiting = () => load() === undefined;
  const opens = () => waiting() || list().length > 0;
  const open = () => opens() && machineLoadOpen();
  const strained = () => machineLoadOpen() ? undefined : strainedReading(list());
  return (
    <View class="shrink-0" testID="tools-machine">
      <View role={opens() ? "button" : undefined} testID="tools-row-location" accessibilityLabel={environmentLabel(props.thread)}
        accessibilityState={{ expanded: opens() ? open() : undefined }} tooltip={troubleTip(props.thread.envId)}
        class={`group shrink-0 flex-row items-center gap-2 px-2 ${control[28].height} ${corner.row} ${focusRing}`} classList={{ [rowHover]: opens() }}
        onPress={() => { if (opens()) machineLoadOpen.set(!machineLoadOpen()); }}>
        <Icon name={props.thread.envId === LOCAL ? "laptop" : "cloud"} size={16} tone={isInterrupted(props.thread.envId) ? "warning" : "3"} />
        <Txt grow lines={1} tone="2" hoverTone="1">{environmentLabel(props.thread)}</Txt>
        <If when={strained()}>{(worst) => <Txt size="small" tone={levels[worst().level].tone} lines={1} tabular>{worst().brief}</Txt>}</If>
        <If when={opens()}><View class="-mr-0.5 shrink-0"><Chevron open={open()} size={16} tone="4" /></View></If>
      </View>
      <Reveal open={open()} content={
        <SummaryPlacement.Provider value="inline">
          <SummaryBody testID="tools-open-location">
            <If when={waiting()} else={<Each of={list()} key={(reading) => reading.part}>{(reading) => <LoadLine reading={reading()} />}</Each>}>
              <Each of={awaitedParts(props.thread.envId === LOCAL, platform.os)} key={(part) => part}>
                {(part) => <SummaryLine><SummaryLabel>{partLabels[part()]()}</SummaryLabel><SkeletonBar class="h-1 w-24" fill="soft" /></SummaryLine>}
              </Each>
            </If>
          </SummaryBody>
        </SummaryPlacement.Provider>
      } />
    </View>
  );
}
