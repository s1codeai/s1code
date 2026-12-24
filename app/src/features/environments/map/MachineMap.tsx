import { Canvas, computed, signal, token, View, type AnimatedValue, type GestureResponderEvent, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { clamp, toggled } from "../../../lib/collections";
import { watch } from "../../../lib/reactive";
import { environmentName } from "../../../shared/names";
import type { EnvironmentView } from "../../../store/types";
import { corner } from "../../../ui/control";
import { Icon } from "../../../ui/Icon";
import { motionEnabled, travelPhase } from "../../../ui/motion";
import { Pressable } from "../../../ui/Pressable";
import { focusRing, rowHover, softCard } from "../../../ui/styles";
import { Txt } from "../../../ui/Txt";
import { PeerDirections } from "./PeerDirections";
import { canLinkFrom, peerDash, peerKey, peerWidth, type PeerDirection, type PeerLists } from "./peerLines";
import { linkState, linkStyles, machineIcon, machineNote, machineRoutes, machineWork, type LinkState, type RouteState } from "./machineLink";

import { boundCamera, defaultCamera, draggingLinks, mapRequest, zoomAt, type Camera, type MapRequest, type Point } from "./linkGesture";
import { cameraKey, LinkHandle, MapLegend, MapToolbar } from "./MapControls";

const appWidth = 112;
const badgeRoom = 104;
const foldAfter = 12;

type FoldGroup = "offline" | "off";
type Item =
  | { kind: "machine"; id: string; env: EnvironmentView }
  | { kind: "group"; id: string; group: FoldGroup; count: number; expanded: boolean }
  | { kind: "through"; id: string; peer: PeerDirection }
  | { kind: "add"; id: string };

type Wire = { id: string; envId: string; state: RouteState; network?: string; running: boolean; from: number; to: number };

const routeTone = (state: RouteState) => {
  if (state === "up") return "success";
  return state === "refused" ? "warning" : "3";
};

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

function MachineCard(props: {
  env: EnvironmentView; port: boolean; selected: boolean; target: boolean; checked: boolean; match: boolean; dimmed: boolean;
  links?: number; onPress: () => void; toggle: () => void; register: (ref: ViewRef) => void; focus: (offset: number) => void;
}) {
  const work = computed(() => machineWork(props.env.envId));
  const note = () => machineNote(props.env, work());
  const state = () => linkState(props.env);
  const label = () => environmentName(props.env);
  const routes = () => machineRoutes(props.env).map((route) => route.network).filter(Boolean).join(" · ");
  const text = () => {
    if (state() !== "up") return note().text;
    if (!props.port) return routes() || note().text;
    if (props.links === undefined || work().waiting || work().running) return note().text;
    return props.links ? t("map.outgoing", { count: props.links }) : t("map.noOutgoing");
  };
  const strong = () => props.target || props.checked || props.match;
  return (
    <View class={`h-full relative border bg-raised ${corner.box}`}
      onKeyDown={(event) => {
        if (event.key === "ArrowDown" || event.key === "ArrowUp") props.focus(event.key === "ArrowDown" ? 1 : -1);
        if (event.key === " ") props.toggle();
      }}
      captureKeys={["ArrowDown", "ArrowUp", "Space"]}
      classList={{
        "border-ink": props.selected && !strong(), "border-line-2": !strong() && !props.selected,
        "border-link bg-link/10": strong(), "border-dashed": state() === "off",
        "opacity-60": props.dimmed || (state() === "off" && !props.selected && !props.target),
      }}>
      <View role="button" accessibilityLabel={label()} accessibilityDescription={[...new Set([note().text, routes(), text()].filter(Boolean))].join(" · ")}
        accessibilityState={{ selected: props.selected }} class={`h-full min-w-0 flex-row items-center ${rowHover} ${corner.row} ${focusRing}`}
        testID={`env-map-node-${props.env.envId}`} ref={props.register}
        onPress={(event) => { if (event.modifiers?.shift) props.toggle(); else props.onPress(); }}>
        <View class="min-w-0 flex-1 flex-row items-center gap-2 pl-3 pr-4">
          <View class={`size-6 items-center justify-center bg-surface-2 ${corner.glyph}`}>
            <Icon name={props.checked ? "check" : machineIcon(props.env)} size={16} tone={props.checked ? "link" : "2"} />
            <View class={`absolute -right-0.5 -bottom-0.5 size-2 rounded-full border ${linkStyles[state()].port}`} />
          </View>
          <View class="min-w-0 flex-1 gap-0.5">
            <Txt weight="medium" lines={1} shrink>{label()}</Txt>
            <Txt size="small" tone={note().tone} lines={1} shrink testID={`env-map-note-${props.env.envId}`}>{text()}</Txt>
          </View>
        </View>
      </View>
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
  const request = signal<MapRequest | null>(null);
  const diagram = signal(true);
  const query = signal("");
  const index = signal(0);
  const marked = signal(new Set<string>());
  const refs = new Map<string, ViewRef>();
  const graph = () => props.directory.graph();
  const visible = () => props.machines;
  const needle = () => query().trim().toLocaleLowerCase();
  const matches = computed(() => {
    if (!needle()) return [];
    const direct = visible().filter((env) => [environmentName(env), env.advertisedLabel, ...env.routes.map((route) => route.origin)]
      .some((name) => name.toLocaleLowerCase().includes(needle()))).map((env) => env.envId);
    return [...direct, ...graph().unsaved.filter((peer) => peer.link.label.toLocaleLowerCase().includes(needle())).map((p) => p.target)];
  });
  const hit = () => matches()[index() % Math.max(1, matches().length)];
  const items = computed((): Item[] => [
    ...folded(visible(), opened(), hit() ?? props.selected),
    ...graph().unsaved.map((peer): Item => ({ kind: "through", id: peer.target, peer })),
    { kind: "add", id: "add" },
  ]);
  const wide = () => props.width >= 560;
  const drawn = () => wide() && diagram();
  const inner = () => Math.max(1, props.width - 32);
  const margin = () => drawn() ? Math.min(78, 40 + graph().lines.length * 8) : 16;
  const right = () => inner() - margin();
  const edge = () => drawn() ? Math.max(appWidth + badgeRoom + 34, right() - clamp(Math.round(inner() * 0.39), 200, 284)) : 2;
  const bend = () => edge() - badgeRoom;
  const boxes = computed(() => {
    let top = drawn() ? 23 : 1;
    return items().map((item) => {
      const routes = item.kind === "machine" ? item.env.routes.length : 0;
      const height = item.kind === "machine" ? Math.max(52, drawn() ? routes * 21 + 8 : 0) : 40;
      const box = { id: item.id, y: top + height / 2, height };
      top += height + (drawn() ? 15 : 8);
      return box;
    });
  });
  const content = () => {
    const last = boxes().at(-1);
    return last ? last.y + last.height / 2 + 6 : 0;
  };
  const height = () => drawn() ? clamp(content(), 168, 572) : content();
  const initial = () => Math.max(0.5, Math.min(1, height() / Math.max(content(), 1)));
  const camera = signal<Camera | null>(null);
  const view = computed(() => drawn() ? boundCamera(camera() ?? { ...defaultCamera, zoom: initial() }, inner(), height(), content()) : defaultCamera);
  const fit = () => camera.set(null);
  const zoom = (factor: number, at: Point = { x: inner() - 16, y: height() / 2 }) => {
    camera.set(zoomAt(view(), factor, at));
  };
  const linked = computed(() => items().flatMap((item, i) => item.kind === "machine" ? [{ env: item.env, y: boxes()[i]?.y ?? 0 }] : []));
  const appHeight = () => Math.min(100, Math.max(38, (linked().length - 1) * 10 + 28));
  const middle = computed(() => {
    const first = linked()[0]?.y ?? 0;
    return (first + (linked().at(-1)?.y ?? first)) / 2;
  });
  const wires = computed((): Wire[] => {
    const all = linked().flatMap(({ env, y }) => {
      const rails = machineRoutes(env);
      const running = machineWork(env.envId).running > 0;
      return rails.map((route, i) => ({
        ...route, envId: env.envId, running: route.state === "up" && running, to: y + (i - (rails.length - 1) / 2) * 21,
      }));
    });
    const gap = Math.min(8, (appHeight() - 16) / Math.max(1, all.length - 1));
    return all.map((wire, i) => ({ ...wire, from: middle() + (i - (all.length - 1) / 2) * gap }));
  });
  const paths = computed(() => {
    const positions = new Map(boxes().map((box) => [box.id, box.y]));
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
  const machine = (id: string | undefined | null) => visible().find((env) => env.envId === id);
  const writable = (id: string) => canLinkFrom(props.directory, id);
  const batchSource = () => machine(props.selected) && props.selected && writable(props.selected)
    ? machine(props.selected) : visible().find((env) => writable(env.envId));
  const selected = computed(() => new Set(visible().filter((env) => marked().has(env.envId)).map((env) => env.envId)));
  const destination = (src: string, to?: string) => {
    const source = machine(src);
    if (!source || !writable(src)) return null;
    const item = items().find((row) => row.id === to);
    const stack = item?.kind === "group" ? visible().filter((env) => groupOf(env) === item.group).map((env) => env.envId) : undefined;
    return mapRequest(source, to, selected(), visible(), graph().unsaved, stack);
  };
  const open = (src: string, to?: string) => {
    const next = destination(src, to);
    if (next) request.set(next);
  };
  const drag = draggingLinks({ boxes, left: edge, right, view, open });
  const over = () => drag.preview()?.target;
  const dragHint = () => {
    const preview = drag.preview();
    if (!preview?.target) return t("peer.drag");
    const choice = destination(preview.source, preview.target);
    if (!choice) return t("map.notAvailable");
    if (choice.batch) return t("peer.batchConfirm", { count: choice.selection?.length ?? 0 });
    const target = machine(choice.target);
    const name = target ? environmentName(target) : choice.indirect?.link.label ?? t("env.remote");
    const renewal = props.directory.read(choice.source.envId)?.links.some((link) => peerKey(link) === choice.target);
    if (renewal) return t("map.renew", { name });
    return target?.connection === "online" || choice.indirect?.link.canPair ? t("map.drop", { name }) : t("map.dropCode", { name });
  };
  const center = (id: string) => {
    const box = boxes().find((item) => item.id === id);
    if (!box) return;
    if (!drawn()) {
      refs.get(id)?.reveal({ vertical: "nearest", animated: false });
      return;
    }
    const scale = Math.max(0.9, view().zoom);
    camera.set({ zoom: scale, x: inner() / 2 - (edge() + right()) * scale / 2, y: height() / 2 - box.y * scale });
  };
  watch(hit, (id) => { if (id) center(id); else fit(); });
  const jump = (by: number) => {
    if (!matches().length) return;
    index.update((value) => (value + by) % matches().length);
  };
  const moveFocus = (id: string, offset: number) => {
    const all = linked();
    const next = all[all.findIndex((item) => item.env.envId === id) + offset]?.env.envId;
    if (next) { center(next); refs.get(next)?.focus(); }
  };
  let shift = false;
  let pan: { start: Camera; x: number; y: number; origin: Point; box: boolean } | undefined;
  const rect = signal<{ left: number; top: number; width: number; height: number } | null>(null);
  const stopPan = () => { pan = undefined; shift = false; rect.set(null); };
  const beginPan = (event: GestureResponderEvent) => {
    if (pan) return false;
    const origin = { x: event.locationX, y: event.locationY };
    pan = { start: view(), x: event.pageX, y: event.pageY, origin, box: event.modifiers?.shift ?? shift };
    return true;
  };
  const backgroundMove = (event: GestureResponderEvent) => {
    if (!pan) return;
    const dx = event.pageX - pan.x;
    const dy = event.pageY - pan.y;
    if (pan.box) {
      rect.set({ left: pan.origin.x + Math.min(0, dx), top: pan.origin.y + Math.min(0, dy), width: Math.abs(dx), height: Math.abs(dy) });
    } else camera.set({ ...pan.start, x: pan.start.x + dx, y: pan.start.y + dy });
  };
  const endPan = () => {
    const box = rect();
    if (box) {
      const { x, y, zoom } = view();
      if (box.left <= x + right() * zoom && box.left + box.width >= x + edge() * zoom) {
        const inside = linked().filter((item) => Math.abs(y + item.y * zoom - box.top - box.height / 2) <= box.height / 2 + 24 * zoom);
        marked.set(new Set([...selected(), ...inside.map((item) => item.env.envId)]));
      }
    }
    stopPan();
  };
  const card = (id: string) => {
    const box = boxes().find((box) => box.id === id);
    return { height: box?.height ?? 0, top: box ? box.y - box.height / 2 : 0, left: edge(), right: margin() };
  };
  const clearPicked = () => marked.set(new Set());
  const changeView = (map: boolean) => { drag.cancel(); stopPan(); diagram.set(map); fit(); };
  const batch = () => {
    const source = batchSource();
    if (source) request.set({ source, batch: true, selection: [...selected()] });
  };
  const mode = () => view().zoom;
  const context = () => drag.preview();
  const toolbar = () => props.machines.length > 1 || graph().unsaved.length > 0;
  return (
    <View testID="env-map" class={`p-4 ${softCard}`}>
      <If when={toolbar()}>
        <MapToolbar wide={wide()} graph={drawn()} switchView={changeView} query={query()} change={(value) => { index.set(0); query.set(value); }}
          find={() => jump(1)} matches={matches().length} found={index() % Math.max(1, matches().length)}
          canBatch={!!batchSource() && props.machines.length > 2} batch={batch} selected={selected().size} clear={clearPicked} />
      </If>
      <View class="relative overflow-hidden" testID="env-map-viewport" style={{ height: height() }}
        captureKeys={drawn() ? ["plus", "=", "-", "0"] : "none"} onKeyDown={(event) => cameraKey(event, zoom, fit)}
        onPinch={drawn() ? (event) => zoom(1 + event.delta, event.position) : undefined}>
        <If when={drawn()}>
          <View testID="env-map-background" class="absolute inset-0 cursor-grab"
            onMouseMove={(event) => { shift = event.modifiers.shift; }}
            onTouchStart={(event) => { if (event.modifiers) shift = event.modifiers.shift; }}
            onStartShouldSetResponder={(event) => (event.modifiers?.shift ?? shift) || mode() > initial() || content() * mode() > height()}
            onResponderGrant={beginPan}
            onResponderMove={backgroundMove} onResponderRelease={endPan} onResponderTerminate={stopPan}>
            <Canvas class="pointer-events-none absolute inset-0" draw={(cx) => {
              cx.fillStyle = token("line-2");
              for (let x = 6; x < inner(); x += 16) {
                for (let y = 6; y < height(); y += 16) cx.fillRect(x, y, 1, 1);
              }
            }} />
          </View>
        </If>
        <View class="absolute" style={{ pointerEvents: "box-none", width: inner(), height: content(), left: view().x, top: view().y, transformOrigin: "0px 0px", transform: [{ scale: mode() }] }}>
        <If when={drawn()}>
          <Canvas class="pointer-events-none absolute inset-0" draw={(cx) => {
            const chosen = (wire: Wire) => !props.adding && wire.envId === props.selected;
            for (const wire of [...wires()].sort((a, b) => Number(chosen(a)) - Number(chosen(b)))) {
              const { start, near, far, end } = curve(wire, bend());
              const style = linkStyles[wire.state === "standby" ? "up" : wire.state];
              cx.strokeStyle = wire.state === "up" ? token("success") : style.stroke();
              cx.lineWidth = chosen(wire) && wire.state !== "standby" ? 2 : 1.25;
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
                  <View class="pointer-events-none absolute h-5 items-end justify-center" style={{ top: wire().to - 10, left: bend() - 24, width: badgeRoom + 24 - 14 }}>
                    <View class="max-w-full rounded-full border border-line-1 bg-raised px-1.5" testID={`env-map-wire-${wire().id}-${wire().state}`}>
                      <Txt size="kbd" tone={routeTone(wire().state)} lines={1}>{network()}</Txt>
                    </View>
                  </View>
                )}
              </If>
            )}
          </Each>
        </If>
        <If when={drawn() && paths().length > 0}>
          <Canvas class="pointer-events-none absolute inset-0" draw={(cx) => {
            const x = right() + 1;
            const arrow = (y: number) => {
              cx.setLineDash([]);
              cx.beginPath();
              cx.moveTo(x + 19, y - 4);
              cx.lineTo(x + 14, y);
              cx.lineTo(x + 19, y + 4);
              cx.stroke();
            };
            const all = paths();
            const indexed = all.map((entry, index) => ({ ...entry, index, active: picked() === entry.line.id }));
            for (const { line, start, end, index, active } of indexed.sort((a, b) => Number(a.active) - Number(b.active))) {
              const outer = x + 23 + index * (margin() - 28) / Math.max(1, all.length - 1);
              const half = (y: number, direction: PeerDirection, to: boolean) => {
                const link = direction.link;
                const radius = y === start ? Math.sign(end - start) * 8 : Math.sign(start - end) * 8;
                cx.lineWidth = peerWidth[link.access] + Number(active) * 0.5;
                cx.strokeStyle = props.directory.warning(link) ? token("warning") : token(active ? "fg-1" : "link");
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
          <If when={drawn()}>
            <View class="pointer-events-none absolute left-0 top-0"><Txt tone="3" size="small">{t("map.client")}</Txt></View>
            <View class="pointer-events-none absolute top-0" style={{ left: edge() }}><Txt tone="3" size="small">{t("map.environments")}</Txt></View>
          </If>
          <Each of={items()} key={(item) => item.id}>
            {(item) => (
              <View class="absolute" style={card(item().id)}>
                <If when={machineOf(item())} else={
                  <If when={viaItem(item())} else={
                    <If when={groupItem(item())} else={
                      <PlainCard icon="plus" label={t("machines.add")} selected={props.adding} testID="env-map-node-add"
                        onPress={() => { picked.set(null); props.onAdd(); }} />
                    }>
                      {(fold) => (
                        <PlainCard icon={fold().expanded ? "chevron-down" : "chevron-right"} label={groups[fold().group](fold().count)} expanded={fold().expanded}
                          testID={`env-map-node-${fold().id}`} onPress={() => { opened.update((current) => toggled(current, fold().group, !fold().expanded)); fit(); }} />
                      )}
                    </If>
                  }>
                    {(peer) => (
                      <View class={`h-10 border border-dashed ${corner.box}`} classList={{
                        "border-link": over() === peer().target || hit() === peer().target, "border-line-2": over() !== peer().target && hit() !== peer().target,
                      }}>
                        <Pressable shape="fill" label={peer().link.label} testID={`env-map-via-${peer().target}`}
                          buttonRef={(ref) => refs.set(peer().target, ref)} onPress={() => chooseThrough(peer().target)}>
                          <View class="min-w-0 flex-1 flex-row items-center gap-2 px-3">
                            <Icon name="laptop" size={16} tone="3" />
                            <Txt lines={1} shrink weight="medium">{peer().link.label}</Txt>
                            <View class="min-w-0 flex-1 items-end"><Txt size="small" lines={1} shrink tone="3">{t("peer.onlyAgent")}</Txt></View>
                          </View>
                        </Pressable>
                      </View>
                    )}
                  </If>
                }>
                  {(env) => (
                    <>
                      <MachineCard env={env()} port={drawn()} selected={!props.adding && props.selected === env().envId}
                        target={over() === env().envId} checked={selected().has(env().envId)} match={hit() === env().envId}
                        dimmed={!!needle() && !matches().includes(env().envId)} links={props.directory.read(env().envId)?.supported ? props.directory.read(env().envId)?.links.length : undefined}
                        register={(ref) => refs.set(env().envId, ref)} focus={(offset) => moveFocus(env().envId, offset)}
                        toggle={() => marked.set(toggled(selected(), env().envId, !selected().has(env().envId)))}
                        onPress={() => { picked.set(null); props.onSelect(env().envId); }} />
                      <If when={writable(env().envId)}>
                        <LinkHandle id={env().envId} name={environmentName(env())} top={card(env().envId).height / 2}
                          drag={drag} open={() => open(env().envId)} />
                      </If>
                    </>
                  )}
                </If>
              </View>
            )}
          </Each>
          <If when={context()}>
            {(moving) => (
              <Canvas testID="env-map-drag" class="pointer-events-none absolute inset-0" draw={(cx) => {
                const { point, from } = moving();
                cx.strokeStyle = token("link");
                cx.lineWidth = 2;
                cx.setLineDash([5, 3]);
                cx.beginPath();
                cx.moveTo(from.x, from.y);
                cx.bezierCurveTo(from.x + 40, from.y, point.x - 28, point.y, point.x, point.y);
                cx.stroke();
              }} />
            )}
          </If>
        </View>
        <If when={rect()}>{(box) => <View testID="env-map-selection" class="pointer-events-none absolute border border-link bg-link/10" style={box()} />}</If>
        <If when={context()}>
          {(moving) => (
            <View class={`pointer-events-none absolute max-w-60 border border-line-2 bg-raised px-2 py-1 ${corner.row}`}
              style={{ left: clamp(view().x + moving().point.x * mode() + 12, 0, Math.max(0, inner() - 240)),
                top: clamp(view().y + moving().point.y * mode() + 14, 0, Math.max(0, height() - 36)) }}>
              <Txt size="small" weight="medium" testID="env-map-drag-hint" lines={1}>{dragHint()}</Txt>
            </View>
          )}
        </If>
      </View>
      <If when={drawn() && toolbar()}>
        <MapLegend zoom={mode()} adjust={zoom} fit={fit} links={!!graph().lines.length} />
      </If>
      <PeerDirections machines={props.machines} directory={props.directory} selected={props.adding ? null : props.selected}
        picked={picked()} pick={picked.set} refresh={props.refresh} request={request()} open={(value) => {
          if (value?.batch) request.set(value);
          else if (value && !value.target) open(value.source.envId);
          else request.set(value);
        }} />
    </View>
  );
}
