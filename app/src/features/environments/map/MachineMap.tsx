import { Canvas, computed, signal, token, View, type AnimatedValue } from "nsh";
import { t } from "nsh/i18n";
import { clamp, toggled } from "../../../lib/collections";
import { environmentName } from "../../../shared/names";
import type { EnvironmentView } from "../../../store/types";
import { corner } from "../../../ui/control";
import { Icon } from "../../../ui/Icon";
import { motionEnabled, travelPhase } from "../../../ui/motion";
import { Pressable } from "../../../ui/Pressable";
import { softCard } from "../../../ui/styles";
import { Txt } from "../../../ui/Txt";
import { PeerDirections } from "./PeerDirections";
import { peerDash, peerWidth, type PeerDirection, type PeerLists } from "./peerLines";
import { linkNetwork, linkState, linkStyles, machineIcon, machineNote, machineWork, type LinkState } from "./machineLink";

const appWidth = 112;
const cardHeight = 40;
const pitch = 48;
const badgeRoom = 104;
const foldAfter = 12;

type FoldGroup = "offline" | "off";
type Item =
  | { kind: "machine"; id: string; env: EnvironmentView }
  | { kind: "group"; id: string; group: FoldGroup; count: number; expanded: boolean }
  | { kind: "through"; id: string; peer: PeerDirection }
  | { kind: "add"; id: string };

type Point = { x: number; y: number };
type Wire = { id: string; state: LinkState; network?: string; running: boolean; from: number; to: number };

const groups: Record<FoldGroup, (count: number) => string> = {
  offline: (count) => t("env.map.foldOffline", { count }),
  off: (count) => t("env.map.foldOff", { count }),
};

const foldOf: Partial<Record<LinkState, FoldGroup>> = { down: "offline", off: "off" };

function groupOf(env: EnvironmentView): FoldGroup | undefined {
  return env.kind === "local" || env.pinned ? undefined : foldOf[linkState(env)];
}

function folded(machines: EnvironmentView[], opened: ReadonlySet<string>, selected: string | null): Item[] {
  const item = (env: EnvironmentView): Item => ({ kind: "machine", id: env.envId, env });
  if (machines.length <= foldAfter) return machines.map(item);
  const kept = machines.filter((env) => !groupOf(env)).map(item);
  return [...kept, ...(Object.keys(groups) as FoldGroup[]).flatMap((group): Item[] => {
    const members = machines.filter((env) => groupOf(env) === group);
    if (members.length < 3) return members.map(item);
    const expanded = opened.has(group) || members.some((env) => env.envId === selected);
    return [{ kind: "group", id: `group:${group}`, group, count: members.length, expanded }, ...(expanded ? members.map(item) : [])];
  })];
}

const machineOf = (item: Item) => item.kind === "machine" ? item.env : undefined;
const viaItem = (item: Item) => item.kind === "through" ? item.peer : undefined;
const groupItem = (item: Item) => item.kind === "group" ? item : undefined;

const curve = (wire: Wire, bend: number) => {
  const bow = (bend - appWidth) * 0.55;
  return { start: { x: appWidth, y: wire.from }, near: { x: appWidth + bow, y: wire.from }, far: { x: bend - bow, y: wire.to }, end: { x: bend, y: wire.to } };
};

function travel(wire: Wire, bend: number, edge: number): { at: number[]; points: Point[] } {
  const { start, near, far, end } = curve(wire, bend);
  const steps = 14;
  const turn = (bend - appWidth) / (edge - appWidth);
  const along = Array.from({ length: steps + 1 }, (_, index) => {
    const s = index / steps;
    const rest = 1 - s;
    const mix = (a: number, b: number, c: number, d: number) => rest ** 3 * a + 3 * rest ** 2 * s * b + 3 * rest * s ** 2 * c + s ** 3 * d;
    return { at: s * turn, point: { x: mix(start.x, near.x, far.x, end.x), y: mix(start.y, near.y, far.y, end.y) } };
  });
  return { at: [...along.map((step) => step.at), 1], points: [...along.map((step) => step.point), { x: edge, y: wire.to }] };
}

function Runner(props: { wire: Wire; bend: number; edge: number }) {
  const phase: AnimatedValue = travelPhase();
  const path = computed(() => travel(props.wire, props.bend, props.edge));
  const offset = (axis: "x" | "y") => phase.interpolate({ inputRange: path().at, outputRange: path().points.map((point) => point[axis] - 2.5) });
  return (
    <View class="pointer-events-none absolute left-0 top-0 size-1.25 rounded-full bg-fg-2" accessibilityElementsHidden
      style={{
        opacity: phase.interpolate({ inputRange: [0, 0.12, 0.85, 1], outputRange: [0, 1, 1, 0] }),
        transform: [{ translateX: offset("x") }, { translateY: offset("y") }],
      }} />
  );
}

function MachineCard(props: { env: EnvironmentView; selected: boolean; port: boolean; onPress: () => void }) {
  const work = computed(() => machineWork(props.env.envId));
  const note = () => machineNote(props.env, work());
  const state = () => linkState(props.env);
  const dot = (place: string) => <View class={`size-2 rounded-full border ${linkStyles[state()].port} ${place}`} />;
  return (
    <View class={`relative h-10 border bg-raised ${corner.box}`} classList={{ "border-ink": props.selected, "border-line-2": !props.selected, "opacity-60": state() === "off" && !props.selected }}>
      <Pressable shape="fill" label={environmentName(props.env)} description={note().text} selected={props.selected} testID={`env-map-node-${props.env.envId}`} onPress={props.onPress}>
        <View class="min-w-0 flex-1 flex-row items-center gap-2 px-3">
          <If when={!props.port}>{dot("shrink-0")}</If>
          <Icon name={machineIcon(props.env)} size={16} tone="3" />
          <View class="min-w-18 shrink"><Txt lines={1} weight="medium">{environmentName(props.env)}</Txt></View>
          <View class="min-w-0 flex-1 items-end"><Txt size="small" tone={note().tone} lines={1} testID={`env-map-note-${props.env.envId}`}>{note().text}</Txt></View>
        </View>
      </Pressable>
      <If when={props.port}>{dot("absolute -left-1.25 top-3.75")}</If>
    </View>
  );
}

function PlainCard(props: { label: string; icon: "plus" | "chevron-down" | "chevron-right"; testID: string; selected?: boolean; expanded?: boolean; onPress: () => void }) {
  return (
    <View class={`h-10 border border-dashed ${corner.box}`} classList={{ "border-ink": props.selected === true, "border-line-2": props.selected !== true }}>
      <Pressable shape="fill" label={props.label} selected={props.selected} expanded={props.expanded} testID={props.testID} onPress={props.onPress}>
        <View class="min-w-0 flex-1 flex-row items-center gap-2 px-3">
          <Icon name={props.icon} size={16} tone="3" />
          <Txt lines={1} tone="2">{props.label}</Txt>
        </View>
      </Pressable>
    </View>
  );
}

export function MachineMap(props: {
  machines: EnvironmentView[];
  directory: PeerLists;
  refresh: () => void;
  width: number;
  selected: string | null;
  adding: boolean;
  onSelect: (id: string) => void;
  onAdd: () => void;
}) {
  const opened = signal(new Set<string>());
  const picked = signal<string | null>(null);
  const graph = () => props.directory.graph();
  const items = computed((): Item[] => [
    ...folded(props.machines, opened(), props.selected),
    ...graph().unsaved.map((peer): Item => ({ kind: "through", id: peer.target, peer })),
    { kind: "add", id: "add" },
  ]);
  const drawn = () => props.width >= 560;
  const inner = () => props.width - 32;
  const margin = () => graph().lines.length === 0 || props.width < 400 ? 0 : Math.min(72, 30 + graph().lines.length * 8);
  const right = () => inner() - margin();
  const edge = () => Math.max(appWidth + badgeRoom + 28, right() - clamp(Math.round(inner() * 0.43), 210, 320));
  const bend = () => edge() - badgeRoom;
  const linked = computed(() => items().flatMap((item, index) => item.kind === "machine" ? [{ env: item.env, y: index * pitch + cardHeight / 2 }] : []));
  const appHeight = () => Math.max(cardHeight, (linked().length - 1) * 10 + 28);
  const middle = computed(() => {
    const first = linked()[0]?.y ?? cardHeight / 2;
    return Math.max(appHeight() / 2, (first + (linked().at(-1)?.y ?? first)) / 2);
  });
  const wires = computed((): Wire[] => {
    const all = linked();
    const gap = Math.min(10, (appHeight() - 20) / Math.max(1, all.length - 1));
    return all.map(({ env, y }, index) => {
      const state = linkState(env);
      return {
        id: env.envId, state, network: linkNetwork(env), running: state === "up" && machineWork(env.envId).running > 0,
        from: middle() + (index - (all.length - 1) / 2) * gap, to: y,
      };
    });
  });
  const paths = computed(() => {
    const positions = new Map(items().map((item, i) => [item.id, i * pitch + cardHeight / 2]));
    const spans = graph().lines.flatMap((line) => {
      const start = positions.get(line.first.source);
      const end = positions.get(line.first.target);
      return start === undefined || end === undefined ? [] : [{ line, start, end }];
    });
    const ports = new Map<number, number[]>();
    for (const span of spans) {
      for (const [here, there] of [[span.start, span.end], [span.end, span.start]] as const) {
        const destinations = ports.get(here) ?? [];
        destinations.push(there);
        ports.set(here, destinations);
      }
    }
    for (const [here, list] of ports) {
      list.sort((a, b) => Math.sign(a - here) - Math.sign(b - here) || b - a);
    }
    const offset = (here: number, there: number) => {
      const list = ports.get(here) ?? [];
      return here + (list.indexOf(there) - (list.length - 1) / 2) * Math.min(12, 25 / Math.max(1, list.length - 1));
    };
    return spans.sort((a, b) => Math.abs(a.start - a.end) - Math.abs(b.start - b.end))
      .map(({ line, start, end }) => ({ line, start: offset(start, end), end: offset(end, start) }));
  });
  const chooseThrough = (id: string) => {
    const line = graph().lines.find((item) => item.first.target === id);
    if (line) picked.set(line.id);
  };
  const runners = () => motionEnabled() ? wires().filter((wire) => wire.running) : [];
  return (
    <View testID="env-map" class={`p-4 ${softCard}`}>
      <View class="relative">
        <If when={drawn()}>
          <Canvas class="pointer-events-none absolute inset-0" draw={(cx) => {
            const chosen = (wire: Wire) => !props.adding && wire.id === props.selected;
            for (const wire of [...wires()].sort((a, b) => Number(chosen(a)) - Number(chosen(b)))) {
              const { start, near, far, end } = curve(wire, bend());
              const style = linkStyles[wire.state];
              cx.strokeStyle = chosen(wire) && wire.state !== "refused" ? token("fg-1") : style.stroke();
              cx.lineWidth = chosen(wire) ? 2 : 1.5;
              cx.setLineDash(style.dash);
              cx.beginPath();
              cx.moveTo(start.x, start.y);
              cx.bezierCurveTo(near.x, near.y, far.x, far.y, end.x, end.y);
              cx.lineTo(edge(), end.y);
              cx.stroke();
            }
          }} />
          <Each of={runners()} key={(wire) => wire.id}>{(wire) => <Runner wire={wire()} bend={bend()} edge={edge()} />}</Each>
          <View class={`absolute left-0 flex-row items-center justify-center gap-2 border border-line-2 bg-raised px-3 ${corner.box}`}
            style={{ width: appWidth, height: appHeight(), top: middle() - appHeight() / 2 }}>
            <Icon name="code" size={16} tone="3" />
            <Txt weight="medium" lines={1} shrink>{t("env.map.thisApp")}</Txt>
          </View>
          <Each of={wires()} key={(wire) => wire.id}>
            {(wire) => (
              <If when={wire().network}>
                {(network) => (
                  <View class="pointer-events-none absolute h-10 items-end justify-center" style={{ top: wire().to - cardHeight / 2, left: bend() - 24, width: badgeRoom + 24 - 14 }}>
                    <View class="max-w-full rounded-full border border-line-1 bg-raised px-1.5" testID={`env-map-wire-${wire().id}-${wire().state}`}>
                      <Txt size="kbd" tone={wire().state === "refused" ? "warning" : "3"} lines={1}>{network()}</Txt>
                    </View>
                  </View>
                )}
              </If>
            )}
          </Each>
        </If>
        <If when={margin() > 0}>
          <Canvas class="pointer-events-none absolute inset-0" draw={(cx) => {
            const x = right() + 1;
            const arrow = (y: number) => {
              cx.setLineDash([]);
              cx.beginPath();
              cx.moveTo(x + 5, y - 4);
              cx.lineTo(x, y);
              cx.lineTo(x + 5, y + 4);
              cx.stroke();
            };
            const all = paths();
            const indexed = all.map((entry, index) => ({ ...entry, index, active: picked() === entry.line.id }));
            for (const { line, start, end, index, active } of indexed.sort((a, b) => Number(a.active) - Number(b.active))) {
              const outer = x + 18 + index * (margin() - 23) / Math.max(1, all.length - 1);
              const half = (y: number, direction: PeerDirection, to: boolean) => {
                const link = direction.link;
                const radius = y === start ? Math.sign(end - start) * 8 : Math.sign(start - end) * 8;
                cx.lineWidth = peerWidth[link.access] + Number(active) * 0.5;
                cx.strokeStyle = props.directory.warning(link) ? token("warning") : token(active ? "fg-1" : "fg-3");
                cx.setLineDash(peerDash[link.status]);
                cx.beginPath();
                cx.moveTo(x, y);
                cx.lineTo(outer - 8, y);
                cx.bezierCurveTo(outer, y, outer, y, outer, y + radius);
                cx.lineTo(outer, (start + end) / 2);
                cx.stroke();
                if (to) arrow(y);
              };
              half(start, line.reverse ?? line.first, !!line.reverse);
              half(end, line.first, true);
            }
          }} />
        </If>
        <View class="gap-2" style={{ paddingLeft: drawn() ? edge() : 0, paddingRight: margin() }}>
          <Each of={items()} key={(item) => item.id}>
            {(item) => (
              <If when={machineOf(item())} else={
                <If when={viaItem(item())} else={
                <If when={groupItem(item())} else={
                  <PlainCard icon="plus" label={t("machines.add")} selected={props.adding} testID="env-map-node-add" onPress={props.onAdd} />
                }>
                  {(fold) => (
                    <PlainCard icon={fold().expanded ? "chevron-down" : "chevron-right"} label={groups[fold().group](fold().count)} expanded={fold().expanded}
                      testID={`env-map-node-${fold().id}`} onPress={() => opened.update((current) => toggled(current, fold().group, !fold().expanded))} />
                  )}
                </If>
                }>
                  {(peer) => (
                    <View class={`h-10 border border-dashed border-line-2 ${corner.box}`}>
                      <Pressable shape="fill" label={peer().link.label} testID={`env-map-via-${peer().target}`}
                        onPress={() => chooseThrough(peer().target)}>
                        <View class="min-w-0 flex-1 flex-row items-center gap-2 px-3">
                          <Icon name="laptop" size={16} tone="3" />
                          <Txt lines={1} shrink weight="medium">{peer().link.label}</Txt>
                          <View class="min-w-0 flex-1 items-end"><Txt size="small" lines={1} tone="3">{t("peer.onlyAgent")}</Txt></View>
                        </View>
                      </Pressable>
                    </View>
                  )}
                </If>
              }>
                {(env) => (
                  <MachineCard env={env()} port={drawn()} selected={!props.adding && props.selected === env().envId} onPress={() => { picked.set(null); props.onSelect(env().envId); }} />
                )}
              </If>
            )}
          </Each>
        </View>
      </View>
      <PeerDirections machines={props.machines} directory={props.directory} selected={props.adding ? null : props.selected}
        picked={picked()} pick={picked.set} refresh={props.refresh} />
    </View>
  );
}
