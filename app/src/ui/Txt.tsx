import { reduceMotion, Text, token, type JSX } from "nsh";
import { isCompact } from "./layout";
import type { Tone } from "./Icon";

export type TxtSize = "ui" | "small" | "kbd" | "step" | "body" | "code" | "title" | "heading" | "display";

export type TxtProps = {
  children?: JSX.Element;
  tone?: Tone;
  hoverTone?: "1" | "2" | "3";
  size?: TxtSize;
  weight?: "normal" | "medium" | "semibold";
  lines?: 1 | 2 | 3;
  fade?: boolean;
  grow?: boolean;
  shrink?: boolean;
  pulse?: boolean;
  tabular?: boolean;
  italic?: boolean;
  testID?: string;
};

export const breath = { animationName: "pulse", animationDuration: 2400, animationTimingFunction: "ease-in-out", animationFrameRate: 24 } as const;

export function Txt(props: TxtProps) {
  const size = () => props.size ?? "ui";
  const tone = () => props.tone ?? "1";
  return (
    <Text
      testID={props.testID}
      style={
        props.fade
          ? { maskImage: `linear-gradient(to right, ${token("ink")} 82%, transparent)` }
          : props.pulse === true && !reduceMotion() ? breath : undefined
      }
      classList={{
        "text-[13px] leading-[18px]": size() === "ui",
        "text-[12px] leading-[18px]": size() === "small",
        "text-[11px] leading-4": size() === "kbd",
        "leading-[22px] text-[14px]": size() === "step",
        "text-[15px] leading-6": size() === "body" && !isCompact(),
        "text-[14px] leading-[22px]": size() === "body" && isCompact(),
        "font-mono text-[12px] leading-[19px]": size() === "code",
        "text-[14px] leading-5": size() === "title",
        "text-[42px] leading-[46px] tracking-tight": size() === "display",
        "text-[17px] leading-[22px]": size() === "heading",
        "font-medium": props.weight === "medium",
        "font-semibold": props.weight === "semibold",
        "text-fg-1": tone() === "1",
        "text-fg-2": tone() === "2",
        "text-fg-3": tone() === "3",
        "text-fg-4": tone() === "4",
        "text-on-ink": tone() === "on-ink",
        "text-warning": tone() === "warning",
        "text-success": tone() === "success",
        "text-destructive": tone() === "destructive",
        "group-selected:text-fg-1 group-aria-expanded:text-fg-1": props.hoverTone === "1",
        "group-selected:text-fg-2 group-aria-expanded:text-fg-2": props.hoverTone === "2",
        "group-selected:text-fg-3 group-aria-expanded:text-fg-3": props.hoverTone === "3",
        "line-clamp-1": props.lines === 1,
        "line-clamp-2": props.lines === 2,
        "line-clamp-3": props.lines === 3,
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
