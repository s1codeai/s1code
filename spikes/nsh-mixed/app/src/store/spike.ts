import { signal, type ListRef } from "nsh";
import { Stream, Timeline, type StreamStats, type TimelineState } from "s1-spike-native";

export type StreamMode = "thread" | "task";
export type Payload = "delta" | "full";
export type StreamInfo = { running: boolean; done: boolean; batches: number; mode: string };
export type EndToEnd = { rate: number; avg: number; max: number };

const text = signal("");
const info = signal<StreamInfo>({ running: false, done: false, batches: 0, mode: "" });
const stats = signal<StreamStats | null>(null);
const endToEnd = signal<EndToEnd>({ rate: 0, avg: 0, max: 0 });
const timeline = signal<TimelineState>(Timeline.snapshot());
const payload = signal<Payload>("delta");
const rate = signal(60);

let windowCount = 0;
let windowSum = 0;
let windowMax = 0;
let loadingOlder = false;
let listRef: ListRef | undefined;

Stream.onEvent((event) => {
  if (event.kind === "reset") text.set("");
  else if (event.kind === "append") text.update((current) => current + event.text);
  else if (event.kind === "replace") text.set(event.text);
  info.set({ running: event.running, done: event.done, batches: event.batches, mode: event.mode });
  if (event.sentMs > 0) {
    const latency = Date.now() - event.sentMs;
    windowCount += 1;
    windowSum += latency;
    windowMax = Math.max(windowMax, latency);
  }
});

Stream.onStats((next) => stats.set(next));
Timeline.onChange((next) => timeline.set(next));

setInterval(() => {
  endToEnd.set({ rate: windowCount, avg: windowCount ? windowSum / windowCount : 0, max: windowMax });
  if (info().running) {
    const s = stats();
    console.log(
      `[spike] rate js=${windowCount} rust=${s ? s.rate.toFixed(1) : "-"} e2eAvg=${(windowCount ? windowSum / windowCount : 0).toFixed(1)} e2eMax=${windowMax} rustAvg=${s ? s.latencyAvgMs.toFixed(2) : "-"} rustMax=${s ? s.latencyMaxMs.toFixed(2) : "-"} len=${text().length} mode=${info().mode}`,
    );
  }
  windowCount = 0;
  windowSum = 0;
  windowMax = 0;
}, 1000);

export const streamText = () => text();
export const streamInfo = () => info();
export const streamStats = () => stats();
export const streamEndToEnd = () => endToEnd();
export const timelineState = () => timeline();
export const payloadChoice = () => payload();
export const rateChoice = () => rate();

export function choosePayload(next: Payload) {
  payload.set(next);
}

export function chooseRate(next: number) {
  rate.set(next);
}

export function startStream(mode: StreamMode) {
  return Stream.start(mode, rate(), 4, payload());
}

export function stopStream() {
  Stream.stop();
}

export function bindList(ref: ListRef) {
  listRef = ref;
}

function nextFrame() {
  return new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
}

export async function measurePosition() {
  return listRef ? await listRef.measureScrollPosition() : null;
}

export async function loadOlder(source: string) {
  if (loadingOlder || timeline().exhausted) return;
  loadingOlder = true;
  const before = await measurePosition();
  const added = Timeline.loadOlder();
  timeline.set(Timeline.snapshot());
  await nextFrame();
  await nextFrame();
  const after = await measurePosition();
  const shift = before && after ? after.index - before.index : NaN;
  const drift = before && after ? after.offset - before.offset : NaN;
  console.log(
    `[spike] prepend source=${source} added=${added} before=${before?.index}/${before?.offset.toFixed(1)} after=${after?.index}/${after?.offset.toFixed(1)} shift=${shift} drift=${drift.toFixed(1)}`,
  );
  loadingOlder = false;
}

export function resetTimeline() {
  Timeline.reset();
  timeline.set(Timeline.snapshot());
}
