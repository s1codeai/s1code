import { motionEnabled } from "./motion";
import { pixelRatio, signal, Text, token, type AnimatedNode, type JSX } from "nsh";
import { capDrop, capLift, type LaidLine } from "./capLift";
import { classes, textTone, type Tone } from "./styles";

export type TxtSize = "ui" | "nav" | "small" | "kbd" | "step" | "code" | "title" | "level" | "heading" | "hero" | "stat" | "display";

export type TxtProps = {
  children?: JSX.Element;
  tone?: Tone;
  color?: AnimatedNode | string;
  hoverTone?: "1" | "2";
  size?: TxtSize;
  opticalCenter?: boolean | "label";
  weight?: "normal" | "medium" | "semibold";
  lines?: 1 | 2 | 3;
  fade?: boolean;
  middle?: boolean;
  grow?: boolean;
  shrink?: boolean;
  pulse?: boolean;
  tabular?: boolean;
  italic?: boolean;
  testID?: string;
  onTextLayout?: (event: { lines: { text: string }[] }) => void;
};

export const breath = { animationName: "pulse", animationDuration: 2400, animationTimingFunction: "ease-in-out", animationFrameRate: 24 } as const;

const sizes: Record<TxtSize, string> = {
  ui: "text-[13px] leading-[18px]",
  nav: "text-[14px] leading-5",
  small: "text-[12px] leading-[18px]",
  kbd: "text-[11px] leading-4",
  step: "leading-[22px] text-[14px]",
  code: "font-mono text-[12px] leading-[19px]",
  title: "text-[14px] leading-5",
  level: "text-[15px] leading-[22px]",
  heading: "text-[17px] leading-[22px]",
  hero: "text-[22px] leading-7 tracking-tight",
  stat: "text-[28px] leading-8 tracking-tight",
  display: "text-[42px] leading-[46px] tracking-tight",
};

const weights: Record<NonNullable<TxtProps["weight"]>, string> = {
  normal: "",
  medium: "font-medium",
  semibold: "font-semibold",
};

const hoverTones: Record<"1" | "2", string> = {
  "1": "group-selected:text-fg-1 group-aria-expanded:text-fg-1",
  "2": "group-selected:text-fg-2 group-aria-expanded:text-fg-2",
};

const lineClamps: Record<1 | 2 | 3, string> = {
  1: "line-clamp-1",
  2: "line-clamp-2",
  3: "line-clamp-3",
};

const firstDrops: Partial<Record<TxtSize, number>> = {};

export function Txt(props: TxtProps) {
  const size = () => props.size ?? "ui";
  const label = () => props.opticalCenter === "label";
  const measureKey = () => label() ? `${size()}:${props.children}` : size();
  const drop = signal(label() ? 0 : firstDrops[size()] ?? 0);
  const measuredKey = signal<string>();
  const measure = (event: { lines: LaidLine[] }) => {
    const line = event.lines[0];
    if (line) {
      const measured = capDrop(line, label());
      if (!label()) firstDrops[size()] ??= measured;
      drop.set(measured);
      measuredKey.set(measureKey());
    }
    props.onTextLayout?.(event);
  };
  const look = () => {
    if (props.fade) return { maskImage: `linear-gradient(to right, ${token("ink")} 82%, transparent)` };
    if (props.middle) return { textOverflow: "ellipsis-middle" as const };
    return props.pulse === true && motionEnabled() ? breath : undefined;
  };
  const tinted = () => props.color === undefined ? look() : { ...look(), color: props.color };
  const style = () => {
    if (props.opticalCenter === false) return tinted();
    const translate = capLift(drop(), pixelRatio());
    return translate ? { ...tinted(), translate } : tinted();
  };
  return (
    <Text
      testID={props.testID}
      style={style()}
      onTextLayout={props.opticalCenter === false || measuredKey() === measureKey() ? props.onTextLayout : measure}
      class={classes(
        sizes[props.size ?? "ui"],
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
      }}
    >
      {props.children}
    </Text>
  );
}

