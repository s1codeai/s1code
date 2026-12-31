import { signal, untracked, type Bounds, type ScrollEvent, type ScrollRef, type ViewRef, type ViewStyle } from "nsh";
import { clamp } from "../../lib/collections";
import { latest } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { foldMs, foldSlide, motionEnabled } from "../../ui/motion";
import { doneListing, doneOpen, toggleDoneOpen } from "./view";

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

const ROWS_SHOWN = 0.4;

export function risePlan(spans: { view: Span; content: Span; body: Span }): number | null {
  const { view, content, body } = spans;
  const room = view.top + view.height - body.top;
  const more = Math.min(body.height, view.height * ROWS_SHOWN) - room;
  return more > 0 ? view.top - content.top + more : null;
}

async function spanOf(view: ViewRef | undefined): Promise<Span | null> {
  const spot = await view?.measure();
  return spot ? { top: spot.pagePosition.y, height: spot.bounds.size.height } : null;
}

const EDGE_OUT_MS = 120;
const RISE_MS = 500;

export type DoneSink = ReturnType<typeof doneSink>;

export function doneSink() {
  let list: ScrollRef | undefined;
  let content: ViewRef | undefined;
  let section: ViewRef | undefined;
  let body: ViewRef | undefined;
  const sink = signal<Sink | null>(null);
  const moving = signal(false);
  const edge = signal(1);
  const offset = signal(0);
  const sectionTop = signal(0);
  const headHeight = signal(0);
  const step = pending();
  const ramp = pending();
  const rising = pending();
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
  const land = (y?: number) => {
    ramp.cancel();
    if (y !== undefined) list?.scrollTo({ y, animated: false });
    sink.set(null);
    edge.set(1);
    moving.set(false);
  };
  const spans = async () => {
    const [view, whole, block, rows] = await Promise.all([spanOf(list), spanOf(content), spanOf(section), spanOf(body)]);
    return view && whole && block && rows ? { view, content: whole, section: block, body: rows } : null;
  };
  const rise = (current: () => boolean, animated: boolean) => rising.frame(() => void spans().then((found) => {
    const y = found && current() ? risePlan(found) : null;
    if (y === null) return;
    list?.scrollTo({ y, animated });
    rising.after(RISE_MS, () => {});
  }));
  const holdStill = () => {
    if (rising.waiting()) list?.scrollTo({ y: untracked(offset), animated: false });
    rising.cancel();
  };
  const toggle = () => {
    const current = run();
    const animated = untracked(motionEnabled);
    step.cancel();
    holdStill();
    toggleDoneOpen();
    const opening = untracked(doneOpen);
    const sinking = untracked(sink);
    if (opening && !sinking) rise(current, animated);
    if (!animated) return land();
    moving.set(true);
    if (opening) {
      if (sinking) sink.set({ ...sinking, drop: 0, lift: 0 });
      else edge.set(0);
      edgeTo(1, foldMs);
      return step.after(foldMs, land);
    }
    if (!sinking) sink.set(level);
    void spans().then((found) => {
      if (!current()) return;
      if (!found) return land();
      const next = sinkPlan(found);
      sink.set(next);
      edgeTo(0, EDGE_OUT_MS);
      step.after(foldMs, () => land(next.offset));
    });
  };
  const headGap = (size: number) => doneListing().roots.length > 0
    ? Math.abs(Math.round(offset() + size - sectionTop() - headHeight()))
    : Infinity;
  const slide = (part: "drop" | "lift"): ViewStyle => foldSlide(sink()?.[part]);
  return {
    toggle,
    moving: () => moving(),
    shown: () => doneOpen() || sink() !== null,
    sinking: () => sink() !== null && !doneOpen(),
    fade: (length: number, size: number) => ({
      start: Math.max(Math.min(length, sink()?.offset ?? length), length * edge()),
      end: Math.min(length * edge(), headGap(size)),
    }),
    scrolled: (event: ScrollEvent) => offset.set(event.offset.y),
    placed: ({ bounds }: { bounds: Bounds }) => sectionTop.set(bounds.origin.y),
    headed: ({ bounds }: { bounds: Bounds }) => headHeight.set(bounds.origin.y),
    lift: () => slide("lift"),
    drop: () => slide("drop"),
    list: (view: ScrollRef) => { list = view; },
    content: (view: ViewRef) => { content = view; },
    section: (view: ViewRef) => { section = view; },
    body: (view: ViewRef) => { body = view; },
  };
}
