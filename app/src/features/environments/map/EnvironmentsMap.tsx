import { Canvas, computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { desktopText } from "../../../i18n/locale";
import { toggled } from "../../../lib/collections";
import { environmentName } from "../../../shared/names";
import { LOCAL } from "../../../store/session";
import type { ConnectEnvironmentView, EnvironmentView } from "../../../store/types";
import { Glyph } from "../../../ui/Glyph";
import { Icon } from "../../../ui/Icon";
import { Pressable } from "../../../ui/Pressable";
import { Txt } from "../../../ui/Txt";
import { CloudRow } from "../CloudRow";
import { environmentStatus, routeNetworkName } from "../presentation";
import { RemoteStatus } from "../RemoteStatus";
import type { RelayAvailability } from "./relayAvailability";
import { routeState, routeStyles, type RouteState } from "./routeState";

const clientWidth = 112;
const cardWidth = 238;
const cardHeight = 88;
const laneHeight = 30;
const cardGap = 8;

type Wire = { id: string; network?: string; state: RouteState; bare?: boolean };
type FoldGroup = "offline" | "off" | "offered";

type Node =
  | { kind: "local"; id: string; wires: Wire[] }
  | { kind: "remote"; id: string; env: EnvironmentView; wires: Wire[] }
  | { kind: "offered"; id: string; env: ConnectEnvironmentView; wires: Wire[] }
  | { kind: "add"; id: string; wires: Wire[] }
  | { kind: "group"; id: string; group: FoldGroup; count: number; expanded: boolean; wires: Wire[] };

const groups: Record<FoldGroup, (count: number) => string> = {
  offline: (count) => t("env.map.foldOffline", { count }),
  off: (count) => t("env.map.foldOff", { count }),
  offered: (count) => t("env.map.foldOffered", { count }),
};

const groupStates: Record<FoldGroup, RouteState> = {
  offline: "down",
  off: "idle",
  offered: "offered",
};

function groupOf(node: Node): FoldGroup | undefined {
  if (node.kind === "offered") return "offered";
  if (node.kind !== "remote" || node.env.pinned) return;
  if (!node.env.enabled) return "off";
  if (node.env.phase === "offline" || node.env.phase === "blocked" || node.env.phase === "available") return "offline";
}

function foldNodes(nodes: Node[], opened: Set<string>, selected: string | null): Node[] {
  if (nodes.length <= 12) return nodes;
  const grouped = new Map<FoldGroup, { count: number; expanded: boolean }>();
  for (const node of nodes) {
    const group = groupOf(node);
    if (!group) continue;
    const previous = grouped.get(group);
    grouped.set(group, {
      count: (previous?.count ?? 0) + 1,
      expanded: previous?.expanded === true || opened.has(group) || node.id === selected,
    });
  }
  const seen = new Set<FoldGroup>();
  const result: Node[] = [];
  for (const node of nodes) {
    const group = groupOf(node);
    const members = group && grouped.get(group);
    if (!group || !members || members.count < 3) {
      result.push(node);
      continue;
    }
    if (!seen.has(group)) {
      const wires = members.expanded ? [] : [{ id: "summary", state: groupStates[group] }];
      result.push({ kind: "group", id: `group:${group}`, group, ...members, wires });
      seen.add(group);
    }
    if (members.expanded) result.push(node);
  }
  return result;
}

function layout(nodes: Node[]) {
  let top = 0;
  return nodes.map((node) => {
    const height = Math.max(cardHeight, node.wires.length * laneHeight + 12);
    const start = top + (height - node.wires.length * laneHeight) / 2;
    top += height + cardGap;
    return { node, height, wires: node.wires.map((wire, index) => ({ ...wire, y: start + (index + 0.5) * laneHeight })) };
  });
}

function MapNode(props: {
  node: Node;
  local?: EnvironmentView;
  selected: string | null;
  availability: ReadonlyMap<string, RelayAvailability>;
  onSelect: (id: string) => void;
  onAdd?: () => void;
  onToggleGroup: (node: Extract<Node, { kind: "group" }>) => void;
}) {
  const offered = () => props.node.kind === "offered" ? props.node : undefined;
  const adding = () => props.node.kind === "add";
  const remote = () => props.node.kind === "remote" ? props.node.env : undefined;
  const group = () => props.node.kind === "group" ? props.node : undefined;
  const label = () => {
    const env = remote();
    const stack = group();
    if (env) return environmentName(env);
    if (stack) return groups[stack.group](stack.count);
    return adding() ? t("remote.add") : desktopText("settings.env.thisMac");
  };
  const selected = () => props.selected === props.node.id;
  const expanded = () => group()?.expanded;
  const icon = () => {
    if (group()) return expanded() ? "chevron-down" : "chevron-right";
    if (adding()) return "plus";
    return remote() ? "cloud" : "laptop";
  };
  return (
    <If when={offered()} else={
      <View class="h-full justify-center rounded-(--radius-box) border"
        classList={{ "border-focus": selected(), "border-line-2": !selected(), "bg-raised": !adding(), "border-dashed": adding() }}>
        <Pressable
          shape="fill"
          label={label()}
          selected={selected()}
          expanded={expanded()}
          testID={`env-map-node-${props.node.id}`}
          onPress={() => {
            const stack = group();
            if (stack) props.onToggleGroup(stack);
            else if (adding()) props.onAdd?.();
            else props.onSelect(props.node.id);
          }}
        >
          <View class="min-w-0 flex-1 gap-0.5 px-3">
            <View class="min-w-0 flex-row items-center gap-2">
              <Icon name={icon()} size={16} tone="3" />
              <Txt lines={1} weight="medium" tone={adding() ? "2" : "1"} shrink>{label()}</Txt>
            </View>
            <If when={adding()}><Txt size="small" tone="3" lines={2}>{t("env.map.addHint")}</Txt></If>
            <If when={remote()}>{(env) => <RemoteStatus env={env()} compact />}</If>
            <If when={props.node.kind === "local"}>
              <View class="flex-row items-center gap-1">
                <Glyph kind={environmentStatus(props.local).glyph} />
                <Txt size="small" tone={environmentStatus(props.local).tone}>{environmentStatus(props.local).text}</Txt>
              </View>
            </If>
          </View>
        </Pressable>
      </View>
    }>
      {(node) => <CloudRow env={node().env} availability={props.availability.get(node().id)} selected={selected()} select={() => props.onSelect(node().id)} />}
    </If>
  );
}

export function EnvironmentsMap(props: {
  local?: EnvironmentView;
  remote: EnvironmentView[];
  cloud: ConnectEnvironmentView[];
  availability: ReadonlyMap<string, RelayAvailability>;
  selected: string | null;
  onSelect: (id: string) => void;
  onAdd?: () => void;
}) {
  const opened = signal(new Set<string>());
  const localState = (): RouteState => {
    if (props.local?.connection === "online") return "in-use";
    return props.local?.connection === "connecting" ? "trying" : "down";
  };
  const rows = computed(() => {
    const nodes: Node[] = [
      ...(props.local ? [{ kind: "local", id: LOCAL, wires: [{ id: LOCAL, network: t("transport.local"), state: localState() }] } satisfies Node] : []),
      ...props.remote.map((env): Node => ({
        kind: "remote", id: env.envId, env,
        wires: env.routes.map((route) => ({ id: route.id, network: routeNetworkName(route), state: routeState(env, route) })),
      })),
      ...props.cloud.map((env): Node => ({
        kind: "offered", id: env.envId, env, wires: [{ id: "offer", network: t("route.connect"), state: "offered" }],
      })),
      ...(props.onAdd && props.remote.length + props.cloud.length === 0
        ? [{ kind: "add", id: "add", wires: [{ id: "add", state: "offered", bare: true }] } satisfies Node]
        : []),
    ];
    return layout(foldNodes(nodes, opened(), props.selected));
  });
  const center = computed(() => {
    const height = rows().reduce((sum, row) => sum + row.height + cardGap, -cardGap);
    return Math.min(height / 2, 300);
  });
  return (
    <View testID="env-map" class="min-w-0 gap-2 rounded-(--radius-card) bg-surface-1 px-4 pt-3 pb-4">
      <View class="flex-row justify-between">
        <Txt size="small" tone="3">{t("env.map.thisApp")}</Txt>
        <View style={{ width: cardWidth }}><Txt size="small" tone="3">{t("settings.page.environment")}</Txt></View>
      </View>
      <View class="relative">
        <Canvas class="absolute inset-0" draw={(cx, size) => {
          const end = size.width - cardWidth;
          const gap = end - clientWidth;
          const bend = clientWidth + gap * 0.45;
          if (gap <= 0) return;
          const wires = rows().flatMap((row) => row.wires);
          const last = wires.length - 1;
          const pitch = last > 0 ? Math.min(6, (cardHeight - 18) / last) : 0;
          for (const [index, wire] of wires.entries()) {
            const sourceY = center() + (index - last / 2) * pitch;
            const style = routeStyles[wire.state];
            cx.strokeStyle = style.stroke();
            cx.lineWidth = style.width;
            cx.setLineDash(style.dash);
            cx.beginPath();
            cx.moveTo(clientWidth, sourceY);
            cx.bezierCurveTo(bend, sourceY, clientWidth, wire.y, bend, wire.y);
            cx.lineTo(end, wire.y);
            cx.stroke();
          }
        }} />
        <View class="absolute left-0 flex-row items-center gap-2 rounded-(--radius-box) border border-line-2 bg-raised px-3"
          style={{ width: clientWidth, height: cardHeight, top: center() - cardHeight / 2 }}>
          <Icon name="code" size={16} tone="3" />
          <Txt weight="medium" lines={1} shrink>{t("app.title")}</Txt>
        </View>
        <View style={{ gap: cardGap }}>
          <Each of={rows()} key={(row) => row.node.id}>
            {(row) => (
              <View class="flex-row items-center" style={{ height: row().height, paddingLeft: clientWidth }}>
                <View class="min-w-0 flex-1 items-end justify-center pr-4 pl-1">
                  <Each of={row().wires} key={(wire) => wire.id}>
                    {(wire) => (
                      <View class="max-w-full justify-center" style={{ height: laneHeight }} classList={{ hidden: wire().bare === true }}>
                        <View class="h-[22px] max-w-full flex-row items-center gap-1.5 rounded-full border bg-raised px-2"
                          classList={{ "border-success": wire().state === "in-use", "border-line-1": wire().state !== "in-use" }}
                          testID={`env-map-wire-${row().node.id}-${wire().id}-${wire().state}`}>
                          <If when={wire().network}>
                            {(network) => <Txt size="kbd" tone="1" weight="medium" lines={1} shrink>{network()}</Txt>}
                          </If>
                          <Txt size="kbd" tone={routeStyles[wire().state].tone} lines={1} shrink>{routeStyles[wire().state].label()}</Txt>
                        </View>
                      </View>
                    )}
                  </Each>
                </View>
                <View class="h-full" style={{ width: cardWidth }}>
                  <MapNode
                    node={row().node}
                    local={props.local}
                    selected={props.selected}
                    availability={props.availability}
                    onSelect={props.onSelect}
                    onAdd={props.onAdd}
                    onToggleGroup={(stack) => {
                      if (stack.expanded && groupOf(rowForSelection()) === stack.group) props.onSelect(rows()[0]?.node.id ?? LOCAL);
                      if (opened().has(stack.group) === stack.expanded) opened.update((current) => toggled(current, stack.group));
                    }}
                  />
                </View>
              </View>
            )}
          </Each>
        </View>
      </View>
    </View>
  );

  function rowForSelection(): Node {
    return rows().find((entry) => entry.node.id === props.selected)?.node ?? { kind: "local", id: LOCAL, wires: [] };
  }
}
