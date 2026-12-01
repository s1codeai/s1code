import { colorScheme, effect, reduceMotion, signal, token, View, type JSX } from "nsh";

const corners = [[-1, -1], [1, -1], [-1, 1], [1, 1]] as const;

export function TraceActivity(props: { live: boolean; waiting?: boolean; children: JSX.Element }) {
  const elapsed = signal(0);
  effect(() => {
    if (!props.live || reduceMotion()) return;
    let start: number | undefined;
    let frame: number;
    const update = (now: number) => {
      start ??= now;
      elapsed.set(now - start);
      frame = requestAnimationFrame(update);
    };
    frame = requestAnimationFrame(update);
    return () => cancelAnimationFrame(frame);
  });
  const mask = () => {
    if (!props.live || reduceMotion()) return undefined;
    const center = 50 + 105 * Math.tanh((elapsed() % 3000 - 1150) / 295);
    const dark = colorScheme() === "dark";
    if (center < -45 || center > 145) return { opacity: dark ? 0.75 : 1 };
    const edge = dark ? token("fg-2") : token("ink");
    const peak = dark ? token("ink") : token("fg-3");
    return { maskImage: `linear-gradient(to right, ${edge} ${center - 45}%, ${peak} ${center}%, ${edge} ${center + 45}%)` };
  };
  const position = (x: number, y: number) => {
    const phase = !props.live || reduceMotion() ? 0 : elapsed() % 2500 / 625;
    const pair = Math.floor(phase);
    const progress = Math.min(1, Math.max(0, (phase % 1 - 0.12) / 0.76));
    const angle = (x === y) === (pair % 2 === 0)
      ? Math.PI * progress * progress * (3 - 2 * progress) * (pair < 2 ? 1 : -1)
      : 0;
    return {
      left: 6.5 + 4.5 * (x * Math.cos(angle) - y * Math.sin(angle)),
      top: 6.5 + 4.5 * (x * Math.sin(angle) + y * Math.cos(angle)),
    };
  };
  return (
    <View class="min-w-0 shrink flex-row items-center gap-1.5">
      <If when={props.live || props.waiting}>
        <View class="relative h-4 w-4 shrink-0">
          {corners.map(([x, y]) => <View class="absolute h-[3px] w-[3px] rounded-full bg-warning" style={position(x, y)} />)}
        </View>
      </If>
      <View class="min-w-0 shrink flex-row items-center gap-1.5" style={mask()}>
        {props.children}
      </View>
    </View>
  );
}
