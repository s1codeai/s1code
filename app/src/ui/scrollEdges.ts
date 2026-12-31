import { computed, signal, untracked, type Bounds, type ScrollEvent, type ScrollRef } from "nsh";
import { clamp } from "../lib/collections";

export const FADE = 24;

type ScrollMetrics = { content: number; view: number; offset: number };

type ScrollAxis = "vertical" | "horizontal";

const axes = {
  vertical: { to: "bottom", length: "height", along: "y" },
  horizontal: { to: "right", length: "width", along: "x" },
} as const;

export function scrollEdges(axis: ScrollAxis = "vertical", reach = FADE) {
  const { to, length, along } = axes[axis];
  const metrics = signal<ScrollMetrics>({ content: 0, view: 0, offset: 0 });
  const before = () => metrics().offset;
  const longest = computed(() => Math.min(reach, metrics().view * 0.3));
  const fade = (hidden: number) => clamp(hidden, 0, longest());
  return {
    offset: before,
    size: () => metrics().view,
    limit: () => Math.max(0, metrics().content - metrics().view),
    fade: longest,
    style: (offset = before()) => {
      const after = metrics().content - metrics().view - offset;
      if (offset <= 1 && after <= 1) return undefined;
      const start = offset > 1 ? `transparent, black ${fade(offset)}px` : "black";
      const end = after > 1 ? `black ${metrics().view - fade(after)}px, transparent` : "black";
      return { maskImage: `linear-gradient(to ${to}, ${start}, ${end})` };
    },
    view: ({ bounds }: { bounds: Bounds }) => metrics.update((value) => ({ ...value, view: bounds.size[length] })),
    content: ({ bounds }: { bounds: Bounds }) => metrics.update((value) => ({ ...value, content: bounds.size[length] })),
    scroll: ({ offset, contentSize, size }: ScrollEvent) => metrics.set({ content: contentSize[length], view: size[length], offset: offset[along] }),
  };
}

export function scrollStrip(peek: number) {
  const edges = scrollEdges("horizontal", peek);
  let scroll: ScrollRef | undefined;
  return {
    ...edges,
    ref: (view: ScrollRef) => { scroll = view; },
    bring: (spot: { x: number; width: number }, animated: boolean, margin = peek) => untracked(() => {
      const from = edges.offset();
      const x = clamp(clamp(from, spot.x + spot.width + margin - edges.size(), spot.x - margin), 0, edges.limit());
      if (Math.abs(x - from) > 0.5) scroll?.scrollTo({ x, animated });
    }),
  };
}
