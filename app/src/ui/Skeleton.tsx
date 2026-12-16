import { View } from "nsh";
import { classes } from "./styles";
import { Txt, type TxtProps } from "./Txt";

const fills = { strong: "bg-surface-3", soft: "bg-surface-2" } as const;

export function SkeletonBar(props: { class: string; fill?: keyof typeof fills }) {
  return <View class={classes("shrink-0 rounded-full", fills[props.fill ?? "strong"], props.class)} />;
}

export function SkeletonIcon() {
  return <View class={`size-4 shrink-0 rounded-(--radius-glyph) ${fills.strong}`} />;
}

export function SkeletonTxt(props: TxtProps & { loading: boolean; bar: string }) {
  return (
    <If when={props.loading} else={<Txt {...props} />}>
      <View class={classes("relative shrink-0", props.bar)}>
        <Txt size={props.size}>{" "}</Txt>
        <View class={`absolute inset-x-0 rounded-full ${fills.strong}`} style={{ top: "28%", bottom: "28%" }} />
      </View>
    </If>
  );
}
