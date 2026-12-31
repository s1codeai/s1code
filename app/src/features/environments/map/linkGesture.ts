import { signal, type GestureResponderEvent } from "nsh";
import { clamp } from "../../../lib/collections";
import type { EnvironmentView } from "../../../store/types";
import type { PeerDirection } from "./peerLines";

export type MapRequest = {
  source: EnvironmentView;
  target?: string;
  batch?: boolean;
  presetOnly?: boolean;
  selection?: string[];
  indirect?: PeerDirection;
};

export type Point = { x: number; y: number };
export type Box = { id: string; y: number; height: number };
export type MapDrag = { from: Point; point: Point; source: string; target?: string };

export function dropTarget(boxes: Box[], left: number, right: number, source: string, point: Point) {
  if (point.x < left || point.x > right + 12) return undefined;
  return boxes.find((box) => box.id !== source && Math.abs(point.y - box.y) <= box.height / 2)?.id;
}

export function mapRequest(source: EnvironmentView, target: string | undefined, selected: ReadonlySet<string>,
  saved: EnvironmentView[], through: PeerDirection[], stack: string[] | undefined): MapRequest | null {
  if (target === source.envId) return null;
  if (target && !stack && !saved.some((env) => env.envId === target) && !through.some((item) => item.target === target)) return null;
  const batch = stack ?? (!target || selected.has(target) ? [...selected] : []);
  const targets = saved.filter((env) => env.envId !== source.envId && batch.includes(env.envId)).map((env) => env.envId);
  if (targets.length) return { source, batch: true, selection: targets, presetOnly: true };
  if (!target) return { source };
  if (saved.some((env) => env.envId === target)) return { source, target };
  const indirect = through.find((item) => item.target === target);
  return indirect ? { source, target, indirect } : null;
}

export type Camera = { zoom: number; x: number; y: number };
export const defaultCamera: Camera = { zoom: 1, x: 0, y: 0 };

export function boundCamera(next: Camera, width: number, height: number, content: number): Camera {
  const { zoom } = next;
  const x = width * (1 - zoom);
  const y = height - content * zoom;
  return {
    zoom,
    x: x >= 0 ? x / 2 : clamp(next.x, x, 0),
    y: y >= 0 ? y / 2 : clamp(next.y, y, 0),
  };
}

export function zoomAt(current: Camera, factor: number, pivot: Point): Camera {
  const zoom = clamp(current.zoom * factor, 0.5, 2);
  const ratio = zoom / current.zoom;
  return { zoom, x: pivot.x + (current.x - pivot.x) * ratio, y: pivot.y + (current.y - pivot.y) * ratio };
}

export function draggingLinks(input: {
  boxes: () => Box[];
  left: () => number;
  right: () => number;
  view: () => Camera;
  open: (from: string, to?: string) => void;
}) {
  const preview = signal<MapDrag | null>(null);
  let held: { id: string; pointer: number; x: number; y: number; zoom: number; from: Point; moved: boolean } | undefined;
  const cancel = () => {
    held = undefined;
    preview.set(null);
  };
  const begin = (id: string, event: GestureResponderEvent) => {
    const box = input.boxes().find((item) => item.id === id);
    if (held || !box) return false;
    const zoom = input.view().zoom;
    const from = { x: input.right(), y: box.y };
    held = { id, pointer: event.identifier, from, x: event.pageX, y: event.pageY, moved: false, zoom };
    return true;
  };
  const move = (event: GestureResponderEvent) => {
    const down = held;
    if (!down || down.pointer !== event.identifier) return;
    const source = input.boxes().find((item) => item.id === down.id);
    if (source?.y !== down.from.y || input.right() !== down.from.x || input.view().zoom !== down.zoom) return cancel();
    const dx = event.pageX - down.x;
    const dy = event.pageY - down.y;
    if (!down.moved && Math.hypot(dx, dy) < 4) return;
    down.moved = true;
    const point = { x: down.from.x + dx / down.zoom, y: down.from.y + dy / down.zoom };
    const target = dropTarget(input.boxes(), input.left(), input.right(), down.id, point);
    preview.set({ source: down.id, from: down.from, point, target });
  };
  const release = (event: GestureResponderEvent) => {
    if (held?.pointer !== event.identifier) return;
    move(event);
    if (!held) return;
    const { id, moved } = held;
    const target = preview()?.target;
    cancel();
    if (!moved || target) input.open(id, target);
  };
  return { preview, begin, move, release, cancel, active: () => !!held };
}
export type LinkGesture = ReturnType<typeof draggingLinks>;
