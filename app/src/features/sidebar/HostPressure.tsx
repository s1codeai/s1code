import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { joinDots, storageSize } from "../../i18n/format";
import { pending } from "../../lib/timers";
import { hostPressures } from "../../store/hostPressure";
import { environmentOf, isOnline, LOCAL } from "../../store/session";
import type { HostPressureKind, HostPressureView } from "../../store/types";
import { environmentName } from "../../shared/names";
import { Menu, MenuHeader, MenuIconTrigger, MenuItem, MenuSeparator } from "../../ui/Menu";
import { Pop } from "../../ui/motion";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { dismissals, hide, shownKinds, titleGroup, titleGroups, type HideChoice, type Strained } from "./hostPressureHide";

type Group = ReturnType<typeof titleGroup>;

const MAX_NAMES = 3;

const titles: Record<Group, () => string> = {
  memory: () => t("host.memory"),
  disk: () => t("host.disk"),
  overload: () => t("host.overload"),
};

const namedTitles: Record<Group, (env: string) => string> = {
  memory: (env) => t("host.memoryOn", { env }),
  disk: (env) => t("host.diskOn", { env }),
  overload: (env) => t("host.overloadOn", { env }),
};

const machineTitles: Record<Group, (count: number) => string> = {
  memory: (count) => t("host.machinesMemory", { count }),
  disk: (count) => t("host.machinesDisk", { count }),
  overload: (count) => t("host.machinesOverload", { count }),
};

const briefs: Record<HostPressureKind, (pressure: HostPressureView) => string> = {
  memory: (pressure) => pressure.agentBytes == null
    ? t("host.memoryBrief")
    : t("host.agentBytes", { size: storageSize(pressure.agentBytes) }),
  disk: (pressure) => pressure.diskFreeBytes == null
    ? t("host.diskFull")
    : t("host.diskBrief", { free: storageSize(pressure.diskFreeBytes) }),
  cpu: () => t("host.cpuBrief"),
  io: () => t("host.ioBrief"),
};

const explanations: Record<HostPressureKind, (pressure: HostPressureView) => string> = {
  memory: (pressure) => pressure.agentBytes == null
    ? t("host.memoryExplain")
    : t("host.agentBytesExplain", { size: storageSize(pressure.agentBytes) }),
  disk: (pressure) => pressure.diskFreeBytes == null
    ? t("host.diskFull")
    : t("host.diskExplain", { free: storageSize(pressure.diskFreeBytes) }),
  cpu: () => t("host.cpuExplain"),
  io: () => t("host.ioExplain"),
};

const hideChoices: { choice: HideChoice; label: () => string }[] = [
  { choice: "untilClear", label: () => t("host.hideUntilClear") },
  { choice: "hour", label: () => t("host.hideHour") },
  { choice: "tomorrow", label: () => t("host.hideTomorrow") },
];

const machineName = (envId: string) => environmentName(environmentOf(envId), envId);

const kindTitle = (kind: HostPressureKind) => titles[titleGroup(kind)]();

const problems = (entry: Strained) => joinDots(titleGroups(entry.kinds).map(kindTitle));

function title(strained: Strained[]): string {
  const [first] = strained;
  if (!first) return "";
  if (strained.length > 1) {
    const groups = new Set(strained.flatMap((entry) => entry.kinds.slice(0, 1).map(titleGroup)));
    const [only] = groups;
    return groups.size === 1 && only ? machineTitles[only](strained.length) : t("host.machinesMixed", { count: strained.length });
  }
  if (first.envId === LOCAL) return problems(first);
  const groups = titleGroups(first.kinds);
  const [only] = groups;
  return groups.length === 1 && only ? namedTitles[titleGroup(only)](machineName(first.envId)) : t("host.problemsOn", { env: machineName(first.envId), problems: problems(first) });
}

function detail(strained: Strained[]): string {
  const [first] = strained;
  if (!first) return "";
  if (strained.length === 1) return joinDots(first.kinds.slice(0, 1).map((kind) => briefs[kind](first.pressure)));
  const names = strained.map((entry) => machineName(entry.envId));
  const shown = joinDots(names.slice(0, MAX_NAMES));
  return names.length > MAX_NAMES ? `${shown} ${t("host.more", { count: names.length - MAX_NAMES })}` : shown;
}

function MachineSummary(props: { entry: Strained }) {
  return (
    <View class="gap-2.5">
      <Each of={titleGroups(props.entry.kinds)} key={(kind) => kind}>{(kind) => (
        <View class="gap-0.5" testID={`host-pressure-kind-${kind()}`}>
          <Txt size="small" weight="semibold">{kindTitle(kind())}</Txt>
          <Txt size="small" tone="2">{explanations[kind()](props.entry.pressure)}</Txt>
        </View>
      )}</Each>
    </View>
  );
}

function MachinesSummary(props: { strained: Strained[] }) {
  const line = (entry: Strained) => {
    const free = entry.kinds.includes("disk") && entry.pressure.diskFreeBytes != null
      ? [t("host.diskBrief", { free: storageSize(entry.pressure.diskFreeBytes) })]
      : [];
    return joinDots([...titleGroups(entry.kinds).map(kindTitle), ...free]);
  };
  return (
    <View class="gap-2.5">
      <Txt size="small" weight="semibold">{title(props.strained)}</Txt>
      <Each of={props.strained} key={(entry) => entry.envId}>{(entry) => (
        <View class="gap-0.5" testID={`host-pressure-machine-${entry().envId}`}>
          <Txt size="small" weight="medium" lines={1}>{machineName(entry().envId)}</Txt>
          <Txt size="small" tone="2">{line(entry())}</Txt>
        </View>
      )}</Each>
    </View>
  );
}

export function HostPressureButton() {
  const now = signal(Date.now());
  pending().every(60_000, () => now.set(Date.now()));
  const strained = computed((): Strained[] => hostPressures()
    .filter(({ envId }) => isOnline(envId))
    .map(({ envId, pressure }) => ({ envId, pressure, kinds: shownKinds(dismissals(), envId, pressure, now()) }))
    .filter((entry) => entry.kinds.length > 0)
    .sort((left, right) => Number(right.envId === LOCAL) - Number(left.envId === LOCAL)));
  const label = () => title(strained());
  const choose = (choice: HideChoice) => {
    const at = Date.now();
    dismissals.set(hide(dismissals(), strained(), choice, at));
    now.set(at);
  };
  return (
    <If when={strained().length > 0}>
      <Pop class="shrink-0">
        <Menu label={label()} placement="top" align="start" width="default"
          trigger={
            <MenuIconTrigger testID="sidebar-host-pressure" icon="alert-circle" tone="warning" label={label()}
              tooltip={<Tip label={label()} detail={detail(strained())} placement="top" />} />
          }>
          <View class="px-[9px] pt-1.5 pb-2" testID="host-pressure-summary">
            <If when={strained().length === 1 ? strained()[0] : undefined} else={<MachinesSummary strained={strained()} />}>
              {(entry) => <MachineSummary entry={entry()} />}
            </If>
          </View>
          <MenuSeparator />
          <MenuHeader label={t("host.hide")} />
          <Each of={hideChoices} key={(item) => item.choice}>{(item) => (
            <MenuItem testID={`host-pressure-hide-${item().choice}`} label={item().label()} compact onSelect={() => choose(item().choice)} />
          )}</Each>
        </Menu>
      </Pop>
    </If>
  );
}
