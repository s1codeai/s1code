import { motionEnabled } from "./motion";
import { OffscreenCanvas, pixelRatio, signal, Text, token, View, type AnimatedNode, type JSX } from "nsh";
import { rememberRecent } from "../lib/collections";
import { baselineDrop, baselineLift, type LaidLine, type TextBox } from "./baseline";
import { classes, textTone, type Tone } from "./styles";

export type TxtSize = "ui" | "nav" | "small" | "kbd" | "step" | "code" | "title" | "level" | "heading" | "hero" | "stat" | "display";

export type TxtProps = {
  children?: JSX.Element;
  tone?: Tone;
  color?: AnimatedNode | string;
  hoverTone?: "1" | "2";
  size?: TxtSize;
  inFlow?: boolean;
  weight?: "normal" | "medium" | "semibold";
  lines?: 1 | 2 | 3;
  fade?: boolean;
  middle?: boolean;
  ellipsisStart?: boolean;
  strike?: boolean;
  linked?: boolean;
  eased?: boolean;
  grow?: boolean;
  shrink?: boolean;
  pulse?: boolean;
  tabular?: boolean;
  italic?: boolean;
  testID?: string;
  onTextLayout?: (event: { lines: { text: string }[] }) => void;
};

export const breath = { animationName: "pulse", animationDuration: 2400, animationTimingFunction: "ease-in-out", animationFrameRate: 24 } as const;

const sizes: Record<TxtSize, TextBox & { look: string }> = {
  ui: { font: 13, line: 18, look: "text-[13px] leading-[18px]" },
  nav: { font: 14, line: 20, look: "text-[14px] leading-5" },
  small: { font: 12, line: 18, look: "text-[12px] leading-[18px]" },
  kbd: { font: 11, line: 16, look: "text-[11px] leading-4" },
  step: { font: 14, line: 22, look: "text-[14px] leading-[22px]" },
  code: { font: 12, line: 19, look: "font-mono text-[12px] leading-[19px]" },
  title: { font: 14, line: 20, look: "text-[14px] leading-5" },
  level: { font: 15, line: 22, look: "text-[15px] leading-[22px]" },
  heading: { font: 17, line: 22, look: "text-[17px] leading-[22px]" },
  hero: { font: 22, line: 28, look: "text-[22px] leading-7 tracking-tight" },
  stat: { font: 28, line: 32, look: "text-[28px] leading-8 tracking-tight" },
  display: { font: 42, line: 46, look: "text-[42px] leading-[46px] tracking-tight" },
};

const weights: Record<NonNullable<TxtProps["weight"]>, string> = {
  normal: "",
  medium: "font-medium",
  semibold: "font-semibold",
};

export type RulerSize = "ui" | "nav" | "small";

const strokes: Record<NonNullable<TxtProps["weight"]>, number> = { normal: 400, medium: 500, semibold: 600 };
const measured = new Map<string, number>();
let ruler: ReturnType<typeof createRuler> | undefined;

function createRuler() {
  return new OffscreenCanvas(1, 1).getContext("2d");
}

export function textWidth(text: string, size: RulerSize = "ui", weight: NonNullable<TxtProps["weight"]> = "normal"): number {
  const font = `${strokes[weight]} ${sizes[size].font}px system-ui`;
  const key = `${font} ${text}`;
  const known = measured.get(key);
  if (known !== undefined) return known;
  ruler ??= createRuler();
  ruler.font = font;
  const width = Math.ceil(ruler.measureText(text).width);
  rememberRecent(measured, key, width, 2000);
  return width;
}

const hoverTones: Record<"1" | "2", string> = {
  "1": "group-selected:text-fg-1",
  "2": "group-selected:text-fg-2",
};

const lineClamps: Record<1 | 2 | 3, string> = {
  1: "line-clamp-1",
  2: "line-clamp-2",
  3: "line-clamp-3",
};

const usualDrops: Partial<Record<TxtSize, number>> = {};

export function LineMark(props: { size?: TxtSize; wide?: boolean; children: JSX.Element }) {
  return <View class="shrink-0 items-center justify-center" classList={{ "min-w-4": props.wide === true }} style={{ height: sizes[props.size ?? "ui"].line }}>{props.children}</View>;
}

export function Txt(props: TxtProps) {
  const size = () => props.size ?? "ui";
  const drop = signal(usualDrops[size()] ?? 0);
  const wrappedAt = signal<TxtSize>();
  const settle = (event: { lines: LaidLine[] }) => {
    const line = event.lines[0];
    if (!line) return;
    const measured = baselineDrop(line, sizes[size()]);
    usualDrops[size()] ??= measured;
    drop.set(measured);
    if (event.lines.length > 1) wrappedAt.set(size());
  };
  const look = () => {
    if (props.fade) return { maskImage: `linear-gradient(to right, ${token("ink")} 82%, transparent)` };
    if (props.ellipsisStart) return { textOverflow: "ellipsis-start" as const };
    if (props.middle) return { textOverflow: "ellipsis-middle" as const };
    return props.pulse === true && motionEnabled() ? breath : undefined;
  };
  const tinted = () => props.color === undefined ? look() : { ...look(), color: props.color };
  const style = () => {
    if (props.inFlow) return tinted();
    const translate = baselineLift(drop(), pixelRatio());
    return translate ? { ...tinted(), translate } : tinted();
  };
  return (
    <Text
      testID={props.testID}
      style={style()}
      onTextLayout={props.inFlow || wrappedAt() === size() ? props.onTextLayout : (event) => {
        settle(event);
        props.onTextLayout?.(event);
      }}
      class={classes(
        sizes[size()].look,
        textTone[props.tone ?? "1"],
        weights[props.weight ?? "normal"],
        props.hoverTone && hoverTones[props.hoverTone],
        props.lines && lineClamps[props.lines],
      )}
      classList={{
        "text-clip": props.lines === 1 && props.fade === true,
        "flex-1 min-w-0": props.grow === true,
        "shrink min-w-0": props.shrink === true,
        "shrink-0": props.grow !== true && props.shrink !== true,
        "tabular-nums": props.tabular === true,
        italic: props.italic === true,
        "line-through": props.strike === true,
        "transition-colors duration-180 ease-out": props.eased === true,
        "group-hover:underline group-focus-visible:underline": props.linked === true,
      }}
    >
      {props.children}
    </Text>
  );
}

