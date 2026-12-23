import { signal, untracked, type ScrollRef, type ViewRef, type ViewStyle } from "nsh";
import { clamp } from "../../lib/collections";
import { latest } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { foldMs, foldSlide, motionEnabled } from "../../ui/motion";
import { doneOpen, toggleDoneOpen } from "./view";

export type Span = { top: number; height: number };
export type Sink = { drop: number; lift: number; offset: number };

const level: Sink = { drop: 0, lift: 0, offset: Infinity };

export function sinkPlan(spans: { view: Span; content: Span; section: Span; body: Span }): Sink {
  const { view, content, section, body } = spans;
  const bottom = (span: Span) => span.top + span.height;
  const scrolled = view.top - content.top;
  const offset = clamp(scrolled, 0, Math.max(0, content.height - body.height - view.height));
  const rest = bottom(view) - (bottom(content) - bottom(section)) - (section.height - body.height);
  return { drop: Math.max(0, rest - section.top), lift: Math.max(0, scrolled - offset), offset };
}

async function spanOf(view: ViewRef | undefined): Promise<Span | null> {
  const spot = await view?.measure();
  return spot ? { top: spot.pagePosition.y, height: spot.bounds.size.height } : null;
}

const EDGE_OUT_MS = 120;

export type DoneSink = ReturnType<typeof doneSink>;

export function doneSink() {
  let list: ScrollRef | undefined;
  let content: ViewRef | undefined;
  let section: ViewRef | undefined;
  let body: ViewRef | undefined;
  const sink = signal<Sink | null>(null);
  const moving = signal(false);
  const edge = signal(1);
  const step = pending();
  const ramp = pending();
  const run = latest();
  const edgeTo = (goal: 0 | 1, ms: number) => {
    const from = untracked(edge);
    const start = Date.now();
    const tick = () => {
      const share = clamp((Date.now() - start) / ms, 0, 1);
      edge.set(from + (goal - from) * share);
      if (share < 1) ramp.frame(tick);
    };
    ramp.frame(tick);
  };
  const land = (offset?: number) => {
    ramp.cancel();
    if (offset !== undefined) list?.scrollTo({ y: offset, animated: false });
    sink.set(null);
    edge.set(1);
    moving.set(false);
  };
  const plan = async (): Promise<Sink | null> => {
    const [view, whole, block, rows] = await Promise.all([spanOf(list), spanOf(content), spanOf(section), spanOf(body)]);
    return view && whole && block && rows ? sinkPlan({ view, content: whole, section: block, body: rows }) : null;
  };
  const toggle = () => {
    const current = run();
    step.cancel();
    toggleDoneOpen();
    if (!untracked(motionEnabled)) return land();
    moving.set(true);
    if (untracked(doneOpen)) {
      const sinking = untracked(sink);
      if (sinking) sink.set({ ...sinking, drop: 0, lift: 0 });
      else edge.set(0);
      edgeTo(1, foldMs);
      return step.after(foldMs, land);
    }
    if (!untracked(sink)) sink.set(level);
    void plan().then((next) => {
      if (!current()) return;
      if (!next) return land();
      sink.set(next);
      edgeTo(0, EDGE_OUT_MS);
      step.after(foldMs, () => land(next.offset));
    });
  };
  const slide = (part: "drop" | "lift"): ViewStyle => foldSlide(sink()?.[part]);
  return {
    toggle,
    moving: () => moving(),
    shown: () => doneOpen() || sink() !== null,
    sinking: () => sink() !== null && !doneOpen(),
    fade: (length: number) => ({ start: Math.max(Math.min(length, sink()?.offset ?? length), length * edge()), end: length * edge() }),
    lift: () => slide("lift"),
    drop: () => slide("drop"),
    list: (view: ScrollRef) => { list = view; },
    content: (view: ViewRef) => { content = view; },
    section: (view: ViewRef) => { section = view; },
    body: (view: ViewRef) => { body = view; },
  };
}
