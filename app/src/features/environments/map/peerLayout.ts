import type { Box } from "./linkGesture";
import type { PeerLine } from "./peerLines";

type Row = Pick<Box, "id" | "height">;
export type Path = { line: PeerLine; x: number; start: number; end: number; badge: number };
const badgePitch = 28;
const maxLanes = 5;

export function peerLayout(rows: Row[], lines: PeerLine[], edge: number, diagram: boolean) {
  const positions = new Map(rows.map((row, i) => [row.id, i]));
  const spans = lines.flatMap((line) => {
    const a = positions.get(line.first.source);
    const b = positions.get(line.first.target);
    if (a === undefined || b === undefined || a === b || !diagram) return [];
    return [{ line, a, b, lo: Math.min(a, b), hi: Math.max(a, b) }];
  }).sort((a, b) => a.hi - a.lo - (b.hi - b.lo));
  const gaps = rows.map(() => ({ badges: 0, lanes: new Set<number>() }));
  const assigned = spans.flatMap((span) => {
    const between = gaps.slice(span.lo, span.hi);
    const lane = Array.from({ length: maxLanes }, (_, i) => i).find((i) => between.every((gap) => !gap.lanes.has(i)));
    if (lane === undefined) return [];
    const centre = (between.length - 1) / 2;
    const gap = between.map((gap, i) => ({ gap, i })).sort((a, b) =>
      a.gap.badges - b.gap.badges || Math.abs(a.i - centre) - Math.abs(b.i - centre))[0];
    if (!gap || gap.gap.badges >= 2) return [];
    for (const entry of between) entry.lanes.add(lane);
    const slot = gap.gap.badges++;
    return [{ ...span, lane, gap: span.lo + gap.i, slot }];
  });
  let y = diagram ? 34 : 10;
  const boxes = rows.map((row, i) => {
    const box = { ...row, y: y + row.height / 2 };
    const badges = gaps[i]?.badges ?? 0;
    y += row.height + (diagram ? Math.max(22, 6 + badgePitch * badges) : 8);
    return box;
  });
  const paths = assigned.flatMap(({ line, a, b, lane, slot, gap }): Path[] => {
    const from = boxes[a];
    const to = boxes[b];
    const above = boxes[gap];
    if (!from || !to || !above) return [];
    const port = (box: Box, sign: number) => box.y + sign * (box.height / 2 - 9 - lane * 2.5);
    return [{
      line, x: edge - 18 - lane * 9, start: port(from, Math.sign(b - a)), end: port(to, Math.sign(a - b)),
      badge: above.y + above.height / 2 + 3 + (slot + 0.5) * badgePitch,
    }];
  });
  const drawn = new Set(paths.map((path) => path.line.id));
  return { boxes, paths, listed: lines.filter((line) => !drawn.has(line.id)) };
}

export function pathAt(paths: Path[], edge: number, point: { x: number; y: number }, tolerance: number): string | null {
  let nearest: string | null = null;
  let distance = tolerance;
  for (const path of paths) {
    const dx = Math.max(0, path.x - point.x, point.x - edge);
    const dy = Math.max(0, Math.min(path.start, path.end) - point.y, point.y - Math.max(path.start, path.end));
    const vertical = Math.hypot(point.x - path.x, dy);
    const horizontal = Math.hypot(dx, Math.min(Math.abs(point.y - path.start), Math.abs(point.y - path.end)));
    if (Math.min(vertical, horizontal) <= distance) {
      distance = Math.min(vertical, horizontal);
      nearest = path.line.id;
    }
  }
  return nearest;
}
