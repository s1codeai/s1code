import { Canvas, computed, Path2D, signal, token, untracked, View, type CanvasRenderingContext2D } from "nsh";
import { clamp } from "../lib/collections";
import { watch } from "../lib/reactive";
import { pending } from "../lib/timers";
import { isInterrupted, LOCAL } from "../store/session";
import { Icon } from "../ui/Icon";
import { animatedValue, crossfade, loopedValue } from "../ui/motion";
import { environmentLabel, environmentTrouble, troubleTip } from "./EnvIndicator";

export type MachinePose = "rest" | "updating" | "restarting" | "done" | "failed";

type Glyph = { body: Path2D; base?: Path2D; tick: Path2D; empty: number; full: number };

const GRID = 16;
const GROWN = 18 / GRID;
const ROOM = 28;
const STROKE = 1.25;
const FIRST_SIP = 0.16;
const BRIM = 0.84;
const CALM = 0.88;
const SETTLE_MS = 600;
const FINISH_MS = 900;
const TICK = 8;
const CREST = 0.42;
const WAVELENGTH = 6.6;

const glyphs: Record<"cloud" | "laptop", Glyph> = {
  cloud: {
    body: new Path2D("M4.5 12.375A2.875 2.875 0 0 1 3.79 6.714A3.625 3.625 0 0 1 10.83 6.153A3.125 3.125 0 1 1 11.25 12.375Z"),
    tick: new Path2D("M5.1 9.1L6.75 10.75L9.75 7.45"),
    empty: 12,
    full: 2.4,
  },
  laptop: {
    body: new Path2D("M4 2.625H12A1.375 1.375 0 0 1 13.375 4V9A1.375 1.375 0 0 1 12 10.375H4A1.375 1.375 0 0 1 2.625 9V4A1.375 1.375 0 0 1 4 2.625Z"),
    base: new Path2D("M1.625 13.125H14.375"),
    tick: new Path2D("M5.6 6.6L7.3 8.3L10.5 4.8"),
    empty: 9.9,
    full: 2.1,
  },
};

function pour(cx: CanvasRenderingContext2D) {
  cx.beginPath();
  cx.moveTo(-WAVELENGTH, GRID);
  for (let x = -WAVELENGTH; x <= GRID + WAVELENGTH; x += 0.4) cx.lineTo(x, CREST * Math.sin((x / WAVELENGTH) * 2 * Math.PI));
  cx.lineTo(GRID + WAVELENGTH, GRID);
  cx.closePath();
  cx.fill();
}

function outline(cx: CanvasRenderingContext2D, glyph: Glyph) {
  cx.stroke(glyph.body);
  if (glyph.base) cx.stroke(glyph.base);
}

function lingering(source: () => boolean): () => boolean {
  const shown = signal(untracked(source));
  const timer = pending();
  watch(computed(source), (active) => {
    timer.cancel();
    if (active) shown.set(true);
    else timer.after(SETTLE_MS, () => shown.set(false));
  });
  return () => shown();
}

export function MachineMark(props: { envId: string; pose: MachinePose; percent?: number; scratch?: boolean; identity?: unknown; tip?: boolean }) {
  const pose = computed(() => props.pose);
  const place = () => `${props.envId} ${String(props.identity)}`;
  const wet = computed(() => pose() === "updating" || pose() === "restarting" || pose() === "done");
  const session = computed<{ wet: boolean; count: number }>((before = { wet: false, count: 0 }) =>
    ({ wet: wet(), count: before.count + (wet() && !before.wet ? 1 : 0) }));
  const target = computed<number>((before = 0) => {
    if (pose() === "updating") return FIRST_SIP + (BRIM - FIRST_SIP) * clamp((props.percent ?? 0) / 100, 0, 1);
    return wet() ? 1 : before;
  });
  const ticked = computed<boolean>((before = false) => pose() === "done" || (!wet() && before));
  const chat = () => props.scratch === true && pose() === "rest";
  const tone = computed(() => {
    if (pose() === "done") return "success";
    if (wet()) return "fg-1";
    return isInterrupted(props.envId) ? "warning" : "fg-3";
  });

  const lively = lingering(wet);
  const zoom = animatedValue(() => wet() ? GROWN : 1, place, "gentle");
  const flood = animatedValue(() => wet() ? 1 : 0, place);
  const depth = animatedValue(() => pose() === "restarting" ? 1 : 0, place);
  const level = animatedValue(target, () => `${place()} ${session().count}`);
  const machineShown = animatedValue(() => {
    if (chat() || pose() === "failed") return 0;
    return wet() && pose() !== "done" ? CALM : 1;
  }, place);
  const chatShown = animatedValue(() => chat() ? 1 : 0, place);
  const alertShown = animatedValue(() => pose() === "failed" ? 1 : 0, place);
  const drift = loopedValue(lively, WAVELENGTH, 1_300);
  const breath = loopedValue(lively, 1, 1_500).interpolate({ inputRange: [0, 0.2, 0.5, 0.8, 1], outputRange: [0, 0.2, 0.6, 0.2, 0] });
  const opacity = flood.mul(breath.mul(depth).mul(-1).add(1));
  const tint = crossfade(tone, 240);
  const finish = crossfade(ticked, FINISH_MS).progress;
  const tick = finish.interpolate({ inputRange: [0, 0.24, 0.42, 0.64], outputRange: [TICK + 1, TICK + 1, TICK * 0.25, 0] });
  const ringScale = finish.interpolate({ inputRange: [0, 0.2, 0.55, 1], outputRange: [1, 1, 1.28, 1.4] });
  const ringOpacity = finish.interpolate({ inputRange: [0, 0.2, 0.21, 1], outputRange: [0, 0, 0.36, 0] });

  const draw = (cx: CanvasRenderingContext2D, size: { width: number; height: number }) => {
    const glyph = glyphs[props.envId === LOCAL ? "laptop" : "cloud"];
    const paint = tint.progress.interpolate({ inputRange: [0, 1], outputRange: [token(tint.previous()), token(tone())] });
    const surface = level.interpolate({ inputRange: [0, 1], outputRange: [glyph.empty, glyph.full] });
    const centre = GRID / 2;
    cx.translate(size.width / 2, size.height / 2);
    cx.scale(zoom, zoom);
    cx.lineWidth = STROKE;
    cx.lineCap = "round";
    cx.lineJoin = "round";
    cx.strokeStyle = paint;
    cx.fillStyle = paint;

    cx.save();
    cx.translate(-centre, -centre);
    cx.save();
    cx.clip(glyph.body);
    cx.globalAlpha = opacity;
    cx.translate(drift.sub(WAVELENGTH), surface);
    pour(cx);
    cx.restore();
    if (ticked()) {
      cx.save();
      cx.globalCompositeOperation = "destination-out";
      cx.globalAlpha = flood;
      cx.lineWidth = 1.5;
      cx.setLineDash([TICK, TICK * 3]);
      cx.lineDashOffset = tick;
      cx.stroke(glyph.tick);
      cx.restore();
    }
    outline(cx, glyph);
    cx.restore();

    if (pose() !== "done") return;
    cx.globalAlpha = ringOpacity;
    cx.scale(ringScale, ringScale);
    cx.translate(-centre, -centre);
    cx.lineWidth = 0.8;
    outline(cx, glyph);
  };

  return (
    <View testID="machine-mark" role={chat() ? undefined : "image"} accessibilityLabel={chat() ? undefined : environmentLabel(props.envId)}
      accessibilityDescription={chat() ? undefined : environmentTrouble(props.envId)}
      tooltip={props.tip && !chat() ? troubleTip(props.envId) : undefined}
      class="relative size-4 shrink-0">
      <View class="pointer-events-none absolute" style={{ left: (GRID - ROOM) / 2, top: (GRID - ROOM) / 2, width: ROOM, height: ROOM, opacity: machineShown }}>
        <Canvas class="size-full" draw={draw} />
      </View>
      <If when={props.scratch}>
        <View class="absolute inset-0" style={{ opacity: chatShown }}><Icon name="chat" size={16} tone="3" /></View>
      </If>
      <View class="absolute inset-0" style={{ opacity: alertShown }}><Icon name="alert-circle" size={16} tone="destructive" /></View>
    </View>
  );
}
