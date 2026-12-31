import { cleanup, context, signal, untracked, type Bounds, type MouseEvent, type Point, type Signal, type ViewRef } from "nsh";
import { pending } from "../lib/timers";
import { headsFor } from "./corridor";

const headingFor = 120;
const trailFor = 90;
export const rowGap = 2;
const ruleMargin = 2;

export type Span = { x: number; width: number };
export type Rule = { view?: ViewRef; shown: Signal<boolean> };
type MenuRowKind = "plain" | "opens" | "off";

type Row = { kind: () => MenuRowKind };

export type Rules = {
  box: (view: ViewRef) => void;
  add: (rule: Rule) => void;
  arrange: () => void;
};

export type Level = {
  sheet: () => boolean;
  drilled: Signal<boolean>;
  inPlace: Signal<number | null>;
  span: Signal<Span | null>;
  icons: Signal<number>;
  checks: Signal<number>;
  rules: Rules;
  light: Light;
};

type Light = {
  row: () => Row | null;
  opened: () => Row | null;
  move: (row: Row, at: Point) => void;
  focus: (row: Row) => void;
  open: (row: Row) => void;
  close: (row: Row, hover: boolean) => void;
  enter: () => void;
  leave: () => void;
  settle: () => void;
  card: (bounds: Bounds | null) => void;
  drop: (row: Row) => void;
};

function rulesOf(): Rules {
  let box: ViewRef | undefined;
  let queued = false;
  const all = new Set<Rule>();
  const place = async () => {
    queued = false;
    const list = [...all];
    const shown = list.map((rule) => untracked(rule.shown));
    const [frame, ...spots] = await Promise.all([box?.measure() ?? null, ...list.map((rule) => rule.view?.measure() ?? null)]);
    if (!frame) return;
    const placed = list
      .flatMap((rule, index) => {
        const spot = spots[index];
        return spot ? [{ rule, shown: shown[index] === true, top: spot.pagePosition.y - frame.pagePosition.y, height: spot.bounds.size.height }] : [];
      })
      .sort((a, b) => a.top - b.top);
    let end = 0;
    const gaps = placed.map((entry) => {
      const margin = entry.shown ? ruleMargin : -rowGap / 2;
      const gap = entry.top - margin - end;
      end = entry.top + entry.height + margin;
      return gap;
    });
    gaps.push(frame.bounds.size.height - end);
    const content = (gap: number | undefined) => gap !== undefined && gap > rowGap + 0.5;
    placed.forEach((entry, index) => entry.rule.shown.set(content(gaps[index]) && gaps.slice(index + 1).some(content)));
  };
  const arrange = () => {
    if (queued) return;
    queued = true;
    void Promise.resolve().then(place);
  };
  return {
    box: (view) => {
      box = view;
      arrange();
    },
    add: (rule) => {
      all.add(rule);
      arrange();
      cleanup(() => {
        all.delete(rule);
        arrange();
      });
    },
    arrange,
  };
}

function trailOf() {
  let points: { at: Point; time: number }[] = [];
  return {
    start(at: Point): Point | undefined {
      const now = Date.now();
      const last = points.at(-1);
      if (last?.at.x === at.x && last.at.y === at.y) return points[0]?.at;
      while (points.length > 1 && now - (points[0]?.time ?? now) > trailFor) points.shift();
      const from = points[0]?.at;
      points.push({ at, time: now });
      return from;
    },
    clear() {
      points = [];
    },
  };
}

function lightOf(around?: Level): Light {
  const lit = signal<Row | null>(null);
  const opened = signal<Row | null>(null);
  const trail = trailOf();
  const hold = pending();
  let held: Row | null = null;
  let keyed = false;
  let card: Bounds | null = null;
  const release = () => {
    hold.cancel();
    held = null;
  };
  const show = (row: Row | null) => {
    if (untracked(opened) === row) return;
    card = null;
    opened.set(row);
  };
  const settle = () => {
    release();
    const open = untracked(opened);
    if (open) lit.set(open);
  };
  const reach = (row: Row) => {
    release();
    keyed = false;
    const kind = untracked(row.kind);
    lit.set(kind === "off" ? null : row);
    if (untracked(opened)) show(kind === "opens" ? row : null);
  };
  return {
    row: () => lit(),
    opened: () => opened(),
    move(row, at) {
      const from = trail.start(at);
      const open = untracked(opened);
      if (open && open !== row && card && from && headsFor(card, from, at)) {
        held = row;
        hold.after(headingFor, () => reach(row));
      } else if (held || untracked(lit) !== row) {
        reach(row);
      }
    },
    focus(row) {
      if (held === row || untracked(lit) === row) return;
      release();
      keyed = true;
      lit.set(row);
    },
    open(row) {
      release();
      lit.set(row);
      show(row);
    },
    close(row, hover) {
      if (hover && held) return;
      if (untracked(opened) === row) show(null);
    },
    enter: () => around?.light.settle(),
    leave() {
      release();
      trail.clear();
      if (!keyed) lit.set(untracked(opened));
    },
    settle,
    card(bounds) {
      card = bounds;
    },
    drop(row) {
      if (held === row) release();
      if (untracked(lit) === row) lit.set(null);
      if (untracked(opened) === row) show(null);
    },
  };
}

export function levelOf(sheet: () => boolean, around?: Level): Level {
  return {
    sheet,
    drilled: signal(false),
    inPlace: signal<number | null>(null),
    span: signal<Span | null>(null),
    icons: signal(0),
    checks: signal(0),
    rules: rulesOf(),
    light: lightOf(around),
  };
}

export const LevelContext = context<Level | null>(null);
export const menuLevel = () => LevelContext() ?? levelOf(() => false);

export function covered(level: Level): () => boolean {
  return () => (level.sheet() && level.drilled()) || level.inPlace() !== null;
}

export type MenuRow = {
  key: Row;
  lit: () => boolean;
  opened: () => boolean;
  move: (event: MouseEvent) => void;
  focus: () => void;
};

export function menuRow(level: Level, kind: () => MenuRowKind): MenuRow {
  const row: Row = { kind };
  cleanup(() => level.light.drop(row));
  return {
    key: row,
    lit: () => level.light.row() === row,
    opened: () => level.light.opened() === row,
    move: (event) => level.light.move(row, event.pagePosition),
    focus: () => level.light.focus(row),
  };
}
