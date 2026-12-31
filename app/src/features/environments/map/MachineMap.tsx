import { Canvas, computed, keymap, signal, token, View, type AnimatedValue, type GestureResponderEvent, type Signal, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { clamp, toggled } from "../../../lib/collections";
import { watch } from "../../../lib/reactive";
import { environmentName, machineName } from "../../../shared/names";
import { matchesMachine } from "../../../shared/machineSearch";
import type { EnvironmentView, PeerListView } from "../../../store/types";
import { dialogShown } from "../../../ui/Dialog";
import { corner } from "../../../ui/control";
import { Icon } from "../../../ui/Icon";
import { ContextMenu } from "../../../ui/Menu";
import { motionEnabled, travelPhase } from "../../../ui/motion";
import { Pressable } from "../../../ui/Pressable";
import { focusRing, rowHover } from "../../../ui/styles";
import { Txt } from "../../../ui/Txt";
import { MachineItems } from "../MachineItems";
import { PeerDirections } from "./PeerDirections";
import { PeerPaths } from "./PeerPaths";
import { pathAt, peerLayout } from "./peerLayout";
import { canLinkFrom, peerKey, type PeerLine, type PeerDirection, type PeerLists } from "./peerLines";
import { linkState, linkStyles, machineIcon, machineNote, machineRoutes, machineWork, type LinkState, type RouteState } from "./machineLink";

import { boundCamera, defaultCamera, draggingLinks, mapRequest, zoomAt, type Camera, type MapRequest, type Point } from "./linkGesture";
import { cameraKey, LinkHandle, MapBatch, MapSearch, MapZoom } from "./MapControls";

const appWidth = 136;
const badgeRoom = 134;
const wirePitch = 22;
const foldAfter = 12;
const searchAfter = 6;

type FoldGroup = "offline" | "off";
type Item =
  | { kind: "machine"; id: string; env: EnvironmentView }
  | { kind: "group"; id: string; group: FoldGroup; count: number; expanded: boolean }
  | { kind: "through"; id: string; peer: PeerDirection };

type Wire = { id: string; envId: string; state: RouteState; network?: string; running: boolean; from: number; to: number; entry: number };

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

const curve = (wire: Wire, origin: number, bend: number) => {
  const bow = (bend - origin) * 0.55;
  return { start: { x: origin, y: wire.from }, near: { x: origin + bow, y: wire.from }, far: { x: bend - bow, y: wire.to }, end: { x: bend, y: wire.to } };
};

function travel(wire: Wire, origin: number, bend: number, edge: number): { at: number[]; points: Point[] } {
  const { start, near, far, end } = curve(wire, origin, bend);
  const steps = 14;
  const turn = (bend - origin) / (edge - origin);
  const along = Array.from({ length: steps + 1 }, (_, index) => {
    const s = index / steps;
    const rest = 1 - s;
    const mix = (a: number, b: number, c: number, d: number) => rest ** 3 * a + 3 * rest ** 2 * s * b + 3 * rest * s ** 2 * c + s ** 3 * d;
    return { at: s * turn, point: { x: mix(start.x, near.x, far.x, end.x), y: mix(start.y, near.y, far.y, end.y) } };
  });
  return { at: [...along.map((step) => step.at), 1], points: [...along.map((step) => step.point), { x: edge, y: wire.entry }] };
}

function Runner(props: { wire: Wire; origin: number; bend: number; edge: number }) {
  const phase: AnimatedValue = travelPhase();
  const path = computed(() => travel(props.wire, props.origin, props.bend, props.edge));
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
  links?: PeerListView; onPress: () => void; toggle: () => void; register: (ref: ViewRef) => void; focus: (offset: number) => void;
}) {
  const work = computed(() => machineWork(props.env.envId));
  const note = () => machineNote(props.env, work());
  const state = () => linkState(props.env);
  const label = () => machineName(props.env);
  const routes = () => machineRoutes(props.env).map((route) => route.network).filter(Boolean).join(" · ");
  const text = () => {
    if (state() !== "up") return note().text;
    if (props.links?.error) return t("map.unavailable");
    if (!props.port) return routes() || note().text;
    if (!props.links?.supported || work().waiting || work().running) return note().text;
    const count = props.links.links.length;
    return count ? t("map.outgoing", { count }) : note().text;
  };
  const strong = () => props.target || props.checked || props.match;
  const card = () => (
    <View class={`h-full relative border bg-raised ${corner.box}`}
      onKeyDown={(event) => {
        if (event.key === "ArrowDown" || event.key === "ArrowUp") props.focus(event.key === "ArrowDown" ? 1 : -1);
        if (event.key === " ") props.toggle();
      }}
      captureKeys={["ArrowDown", "ArrowUp", "Space"]}
      classList={{
        "border-link": props.selected && !strong(), "border-line-2": !strong() && !props.selected,
        "border-link bg-link/10": strong(), "border-2": props.target, "border-dashed": state() === "off",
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
            <Txt weight="medium" lines={props.port ? 2 : 1} shrink>{label()}</Txt>
            <Txt size="small" tone={props.links?.error ? "warning" : note().tone} lines={1} shrink testID={`env-map-note-${props.env.envId}`}>{text()}</Txt>
          </View>
        </View>
      </View>
    </View>
  );
  return <ContextMenu trigger={card()}><MachineItems env={props.env} /></ContextMenu>;
}

function FoldCard(props: { label: string; testID: string; expanded: boolean; onPress: () => void }) {
  return (
    <View class={`h-10 border border-dashed border-line-2 ${corner.box}`}>
      <Pressable shape="fill" label={props.label} expanded={props.expanded} testID={props.testID} onPress={props.onPress}>
        <View class="min-w-0 flex-1 flex-row items-center gap-2 px-3">
          <Icon name={props.expanded ? "chevron-down" : "chevron-right"} size={16} tone="3" />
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
  diagram: boolean;
  picked: Signal<string | null>;
  onSelect: (id: string) => void;
}) {
  const opened = signal(new Set<string>());
  const picked = props.picked;
  const request = signal<MapRequest | null>(null);
  const hovering = signal<string | null>(null);
  const query = signal("");
  const index = signal(0);
  const marked = signal(new Set<string>());
  const refs = new Map<string, ViewRef>();
  const graph = () => props.directory.graph();
  const visible = () => props.machines;
  const needle = () => query().trim().toLocaleLowerCase();
  const matches = computed(() => {
    if (!needle()) return [];
    const direct = visible().filter((env) => matchesMachine(needle(), environmentName(env), env.advertisedLabel)
      || env.routes.some((route) => route.origin.toLocaleLowerCase().includes(needle()))).map((env) => env.envId);
    return [...direct, ...graph().unsaved.filter((peer) => matchesMachine(needle(), peer.link.label)).map((p) => p.target)];
  });
  const hit = () => matches()[index() % Math.max(1, matches().length)];
  const items = computed((): Item[] => [
    ...folded(visible(), opened(), hit() ?? props.selected),
    ...graph().unsaved.map((peer): Item => ({ kind: "through", id: peer.target, peer })),
  ]);
  const drawn = () => props.diagram;
  const inner = () => Math.max(1, props.width - 2);
  const margin = () => drawn() ? clamp(Math.round((inner() - 498) / 3.5), 24, 78) : 20;
  const origin = () => margin() + appWidth;
  const right = () => inner() - margin();
  const edge = () => drawn() ? right() - clamp(Math.round(inner() * 0.32), 186, 222) : 12;
  const bend = () => edge() - badgeRoom;
  const layout = computed(() => peerLayout(items().map((item) => {
    if (item.kind !== "machine") return { id: item.id, height: 44 };
    const card = drawn() && machineName(item.env).length > 16 ? 68 : 56;
    return { id: item.id, height: Math.max(card, drawn() ? item.env.routes.length * wirePitch - 16 : 0) };
  }), graph().lines, edge(), drawn()));
  const boxes = () => layout().boxes;
  const content = () => {
    const last = boxes().at(-1);
    return last ? last.y + last.height / 2 + (drawn() ? 18 : 10) : 0;
  };
  const height = () => drawn() ? clamp(content(), 180, 572) : content();
  const initial = () => Math.max(0.5, Math.min(1, height() / Math.max(content(), 1)));
  const camera = signal<Camera | null>(null);
  const view = computed(() => drawn() ? boundCamera(camera() ?? { ...defaultCamera, zoom: initial() }, inner(), height(), content()) : defaultCamera);
  const fit = () => camera.set(null);
  const zoom = (factor: number, at: Point = { x: inner() - 16, y: height() / 2 }) => {
    camera.set(zoomAt(view(), factor, at));
  };
  const linked = computed(() => items().flatMap((item, i) => item.kind === "machine" ? [{ env: item.env, y: boxes()[i]?.y ?? 0 }] : []));
  const appHeight = () => Math.min(100, Math.max(44, (linked().length - 1) * 8 + 28));
  const middle = computed(() => {
    const first = linked()[0]?.y ?? 0;
    return (first + (linked().at(-1)?.y ?? first)) / 2;
  });
  const wires = computed((): Wire[] => {
    const all = linked().flatMap(({ env, y }) => {
      const rails = machineRoutes(env);
      const running = machineWork(env.envId).running > 0;
      const pitch = Math.min(4, 10 / Math.max(1, rails.length - 1));
      return rails.map((route, i) => ({
        ...route, envId: env.envId, running: route.state === "up" && running,
        to: y + (i - (rails.length - 1) / 2) * wirePitch, entry: y + (i - (rails.length - 1) / 2) * pitch,
      }));
    });
    const gap = Math.min(8, (appHeight() - 16) / Math.max(1, all.length - 1));
    return all.map((wire, i) => ({ ...wire, from: middle() + (i - (all.length - 1) / 2) * gap }));
  });
  const choose = (id: string) => picked.set(picked() === id ? null : id);
  const active = () => graph().lines.some((line) => line.id === picked()) ? picked() : null;
  const lineLabel = (line: PeerLine) => {
    const to = machine(line.first.target);
    const source = machineName(machine(line.first.source));
    const target = to ? machineName(to) : line.first.link.label;
    return line.reverse ? t("map.biLink", { source, target }) : t("peer.canAccess", { source, target });
  };
  const chooseThrough = (id: string) => {
    const line = graph().lines.find((item) => item.first.target === id);
    if (line) picked.set(line.id);
  };
  const runners = () => motionEnabled() ? wires().filter((wire) => wire.running) : [];
  const machine = (id: string | undefined | null) => visible().find((env) => env.envId === id);
  const writable = (id: string) => canLinkFrom(props.directory, id);
  const sources = () => visible().filter((env) => writable(env.envId));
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
    if (!preview?.target) return t("map.dropHint");
    const choice = destination(preview.source, preview.target);
    if (!choice) return t("map.notAvailable");
    if (choice.batch) return t("peer.batchConfirm", { count: choice.selection?.length ?? 0 });
    const target = machine(choice.target);
    const name = target ? machineName(target) : choice.indirect?.link.label ?? t("env.remote");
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
  watch(computed(hit), (id) => { if (id) center(id); else fit(); });
  const jump = (by: number) => {
    if (!matches().length) return;
    index.update((value) => (value + by) % matches().length);
  };
  const selectMachine = (id: string) => {
    picked.set(null);
    if (machine(id)) props.onSelect(id);
    else chooseThrough(id);
  };
  const find = () => {
    const id = hit();
    if (!id) return;
    selectMachine(id);
    center(id);
    refs.get(id)?.focus();
  };
  const moveFocus = (id: string, offset: number) => {
    const all = linked();
    const next = all[all.findIndex((item) => item.env.envId === id) + offset]?.env.envId;
    if (next) { center(next); refs.get(next)?.focus(); }
  };
  const lineAt = (position: Point) => {
    const { x, y, zoom } = view();
    return pathAt(layout().paths, edge(), { x: (position.x - x) / zoom, y: (position.y - y) / zoom }, 6 / zoom);
  };
  const chooseAt = (point: Point) => {
    const id = lineAt(point);
    if (id) choose(id);
    else picked.set(null);
  };
  watch(computed(() => !!active() && !dialogShown()), (enabled) =>
    enabled ? keymap.bind("escape", () => picked.set(null), { when: "notEditing", forFocus: true }) : undefined);
  let shift = false;
  let pan: { start: Camera; x: number; y: number; origin: Point; box: boolean; moved: boolean } | undefined;
  const rect = signal<{ left: number; top: number; width: number; height: number } | null>(null);
  const stopPan = () => { pan = undefined; shift = false; rect.set(null); };
  const beginPan = (event: GestureResponderEvent) => {
    if (pan) return false;
    const origin = { x: event.locationX, y: event.locationY };
    pan = { start: view(), x: event.pageX, y: event.pageY, origin, box: event.modifiers?.shift ?? shift, moved: false };
    return true;
  };
  const backgroundMove = (event: GestureResponderEvent) => {
    if (!pan) return;
    const dx = event.pageX - pan.x;
    const dy = event.pageY - pan.y;
    if (!pan.moved && Math.hypot(dx, dy) < 4) return;
    pan.moved = true;
    if (pan.box) {
      rect.set({ left: pan.origin.x + Math.min(0, dx), top: pan.origin.y + Math.min(0, dy), width: Math.abs(dx), height: Math.abs(dy) });
    } else camera.set({ ...pan.start, x: pan.start.x + dx, y: pan.start.y + dy });
  };
  const endPan = () => {
    if (pan && !pan.moved && !pan.box) chooseAt(pan.origin);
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
  watch(drawn, () => { drag.cancel(); stopPan(); fit(); hovering.set(null); });
  watch(computed(() => props.selected), () => picked.set(null));
  watch(computed(() => items().map((item) => item.id).join("\n")), () => {
    const id = hit();
    if (id) center(id);
    else fit();
  });
  watch(computed(() => graph().lines.map((line) => line.id).join("\n")), () => {
    if (!active()) picked.set(null);
    hovering.set(null);
  });
  const batch = (source: EnvironmentView) => request.set({ source, batch: true, selection: [...selected()] });
  const mode = () => view().zoom;
  const context = () => drag.preview();
  return (
    <View testID="env-map" class={`mt-5 overflow-hidden border border-line-2 bg-background ${corner.card}`}>
      <If when={props.machines.length > searchAfter}>
        <MapSearch query={query()} change={(value) => { index.set(0); query.set(value); }}
          find={find} next={() => jump(1)} matches={matches().length} found={index() % Math.max(1, matches().length)} />
      </If>
      <View class="relative overflow-hidden" testID="env-map-viewport" style={{ height: height() }}
        captureKeys={drawn() ? ["plus", "=", "-", "0"] : "none"} onKeyDown={(event) => cameraKey(event, zoom, fit)}
        onPinch={drawn() ? (event) => zoom(1 + event.delta, event.position) : undefined}>
        <If when={drawn()}>
          <View testID="env-map-background" class={`absolute inset-0 ${focusRing}`} focusable={false} accessibilityElementsHidden
            classList={{ "cursor-grab": !hovering() }}
            onPress={(event) => chooseAt(event.position)}
            onMouseMove={(event) => {
              shift = event.modifiers.shift;
              if (event.pressedButton === null) hovering.set(lineAt(event.position));
            }} onMouseLeave={() => hovering.set(null)}
            onTouchStart={(event) => { if (event.modifiers) shift = event.modifiers.shift; }}
            onStartShouldSetResponder={(event) => (event.modifiers?.shift ?? shift) || mode() > initial() || content() * mode() > height()}
            onResponderGrant={beginPan}
            onResponderMove={backgroundMove} onResponderRelease={endPan} onResponderTerminate={stopPan}>
            <Canvas class="pointer-events-none absolute inset-0" draw={(cx) => {
              cx.fillStyle = token("line-2");
              const step = 24 * mode();
              for (let x = (view().x + step / 2) % step; x < inner(); x += step) {
                for (let y = (view().y + step / 2) % step; y < height(); y += step) cx.fillRect(x, y, 1.5, 1.5);
              }
            }} />
          </View>
        </If>
        <View class="absolute pointer-events-box-none" style={{ width: inner(), height: content(), left: view().x, top: view().y, transformOrigin: "0px 0px", transform: [{ scale: mode() }] }}>
        <If when={drawn()}>
          <Canvas class="pointer-events-none absolute inset-0" draw={(cx) => {
            const chosen = (wire: Wire) => !active() && wire.envId === props.selected;
            for (const wire of [...wires()].sort((a, b) => Number(chosen(a)) - Number(chosen(b)))) {
              const { start, near, far, end } = curve(wire, origin(), bend());
              const style = linkStyles[wire.state === "standby" ? "up" : wire.state];
              cx.strokeStyle = wire.state === "up" ? token("success") : style.stroke();
              cx.lineWidth = chosen(wire) && wire.state !== "standby" ? 2 : 1.25;
              cx.setLineDash(style.dash);
              cx.beginPath();
              cx.moveTo(start.x, start.y);
              cx.bezierCurveTo(near.x, near.y, far.x, far.y, end.x, end.y);
              cx.lineTo(edge() - 50, end.y);
              cx.bezierCurveTo(edge() - 24, end.y, edge() - 36, wire.entry, edge() - 8, wire.entry);
              cx.lineTo(edge(), wire.entry);
              cx.stroke();
            }
          }} />
          <Each of={runners()} key={(wire) => wire.id}>{(wire) => <Runner wire={wire()} origin={origin()} bend={bend()} edge={edge()} />}</Each>
          <View class={`absolute flex-row items-center justify-center gap-2 border border-line-2 bg-raised px-3 ${corner.round}`}
            style={{ left: margin(), width: appWidth, height: appHeight(), top: middle() - appHeight() / 2 }}>
            <Icon name="web" size={16} tone="3" />
            <Txt weight="medium" lines={1} shrink>{t("map.device")}</Txt>
          </View>
          <Each of={wires()} key={(wire) => wire.id}>
            {(wire) => (
              <If when={wire().network}>
                {(network) => (
                  <View class="pointer-events-none absolute h-5 w-22 justify-center" style={{ top: wire().to - 10, left: bend() - 6 }}>
                    <View class="items-center rounded-full border bg-background px-1.5"
                      classList={{ "border-success": wire().state === "up", "border-line-2": wire().state !== "up" }}
                      testID={`env-map-wire-${wire().id}-${wire().state}`}>
                      <Txt size="kbd" tone={routeTone(wire().state)} lines={1}>{network()}</Txt>
                    </View>
                  </View>
                )}
              </If>
            )}
          </Each>
        </If>
          <If when={drawn()}>
            <PeerPaths paths={layout().paths} edge={edge()} selected={active()} hover={hovering()} setHover={hovering.set}
              choose={choose} label={lineLabel} directory={props.directory} />
            <View class="pointer-events-none absolute top-2.5" style={{ left: margin() }}><Txt tone="3" size="small">{t("map.client")}</Txt></View>
            <View class="pointer-events-none absolute top-2.5" style={{ left: edge() }}><Txt tone="3" size="small">{t("map.environments")}</Txt></View>
          </If>
          <Each of={items()} key={(item) => item.id}>
            {(item) => (
              <View class="absolute" style={card(item().id)}>
                <If when={machineOf(item())} else={
                  <If when={viaItem(item())} else={
                    <If when={groupItem(item())}>
                      {(fold) => (
                        <FoldCard label={groups[fold().group](fold().count)} expanded={fold().expanded}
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
                      <MachineCard env={env()} port={drawn()} selected={!active() && props.selected === env().envId}
                        target={over() === env().envId} checked={selected().has(env().envId)} match={hit() === env().envId}
                        dimmed={!!needle() && !matches().includes(env().envId)} links={props.directory.read(env().envId)}
                        register={(ref) => refs.set(env().envId, ref)} focus={(offset) => moveFocus(env().envId, offset)}
                        toggle={() => marked.set(toggled(selected(), env().envId, !selected().has(env().envId)))}
                        onPress={() => selectMachine(env().envId)} />
                      <If when={writable(env().envId)}>
                        <LinkHandle id={env().envId} name={machineName(env())} top={card(env().envId).height / 2}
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
        <If when={drawn() && (camera() || content() > height() + 1)}>
          <MapZoom zoom={mode()} adjust={zoom} fit={fit} fitted={!camera()} />
        </If>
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
      <PeerDirections machines={props.machines} directory={props.directory} listed={layout().listed} label={lineLabel}
        picked={active()} choose={choose} selectMachine={selectMachine} refresh={props.refresh}
        request={request()} open={request.set}
        tools={<If when={props.machines.length > 2}>
          <MapBatch selected={selected().size} most={props.machines.length} clear={clearPicked} sources={sources()} batch={batch} />
        </If>} />
    </View>
  );
}
