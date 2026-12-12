import { reduceMotion, Text, token, View, type JSX } from "nsh";
import { classes, textTone, type Tone } from "./styles";

export type TxtSize = "ui" | "small" | "kbd" | "step" | "code" | "title" | "heading" | "hero" | "display";

export type TxtProps = {
  children?: JSX.Element;
  tone?: Tone;
  hoverTone?: "1" | "2";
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
  onTextLayout?: (event: { lines: { text: string }[] }) => void;
};

export const breath = { animationName: "pulse", animationDuration: 2400, animationTimingFunction: "ease-in-out", animationFrameRate: 24 } as const;

const sizes: Record<TxtSize, string> = {
  ui: "text-[13px] leading-[18px]",
  small: "text-[12px] leading-[18px]",
  kbd: "text-[11px] leading-4",
  step: "leading-[22px] text-[14px]",
  code: "font-mono text-[12px] leading-[19px]",
  title: "text-[14px] leading-5",
  heading: "text-[17px] leading-[22px]",
  hero: "text-[22px] leading-7 tracking-tight",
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

export function Txt(props: TxtProps) {
  const style = () => {
    if (props.fade) return { maskImage: `linear-gradient(to right, ${token("ink")} 82%, transparent)` };
    return props.pulse === true && !reduceMotion() ? breath : undefined;
  };
  return (
    <Text
      testID={props.testID}
      style={style()}
      onTextLayout={props.onTextLayout}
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


export function MiddleTxt(props: Pick<TxtProps, "size" | "tone" | "weight" | "grow" | "shrink" | "hoverTone" | "testID"> & { value: string; tail?: number }) {
  const parts = () => {
    const characters = Array.from(props.value);
    const tail = props.tail ?? 18;
    if (characters.length <= tail + 6) return { start: props.value, end: "" };
    const endLength = Math.min(tail, Math.floor(characters.length / 2));
    return { start: characters.slice(0, -endLength).join(""), end: characters.slice(-endLength).join("") };
  };
  return (
    <View testID={props.testID} accessibilityLabel={props.value} class="min-w-0 flex-row"
      classList={{ "flex-1": props.grow === true, shrink: props.shrink === true }}>
      <Txt size={props.size} tone={props.tone} weight={props.weight} hoverTone={props.hoverTone} shrink lines={1}>{parts().start}</Txt>
      <If when={parts().end}>
        {(end) => <Txt size={props.size} tone={props.tone} weight={props.weight} hoverTone={props.hoverTone} lines={1}>{end()}</Txt>}
      </If>
    </View>
  );
}
