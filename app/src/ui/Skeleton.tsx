import { View, type JSX } from "nsh";
import { slow } from "../lib/reactive";
import { isNarrow } from "./layout";
import { classes, pickerList } from "./styles";
import { Txt, type TxtProps } from "./Txt";

const fills = { strong: "bg-surface-3", soft: "bg-surface-2" } as const;

export function Skeleton(props: { testID?: string; label?: string; class?: string; children: JSX.Element }) {
  const late = slow(() => true);
  return (
    <View testID={props.testID} role="progressbar" accessibilityLabel={props.label}
      class={classes("transition-opacity duration-150 ease-out", props.class)} classList={{ "opacity-0": !late() }}>
      {props.children}
    </View>
  );
}

export function SkeletonBar(props: { class: string; fill?: keyof typeof fills }) {
  return <View class={classes("shrink-0 rounded-full", fills[props.fill ?? "strong"], props.class)} />;
}

export function SkeletonIcon() {
  return <View class={`size-4 shrink-0 rounded-(--radius-glyph) ${fills.strong}`} />;
}

const rowWidths = ["w-23", "w-16", "w-30", "w-19.5", "w-26", "w-14"];

const rowLooks = {
  picker: { list: pickerList, row: "gap-2 px-2.5", height: "h-8", narrow: "h-11" },
  list: { list: "gap-0.5", row: "gap-2 px-2.5", height: "h-8", narrow: "h-8" },
  menu: { list: "gap-0.5", row: "gap-2 px-2", height: "h-7", narrow: "h-11" },
  tree: { list: "", row: "gap-2 pr-2", height: "h-7", narrow: "h-7" },
  setting: { list: "", row: "gap-2.5 px-3", height: "h-12", narrow: "h-12" },
  line: { list: "gap-1", row: "gap-1.5", height: "h-7", narrow: "h-7" },
} as const;

export function SkeletonRows(props: { count?: number; look?: keyof typeof rowLooks; icon?: boolean; inset?: number; label?: string; testID?: string }) {
  const look = () => rowLooks[props.look ?? "picker"];
  return (
    <Skeleton testID={props.testID} label={props.label} class={look().list}>
      <Each of={Array.from({ length: props.count ?? rowWidths.length }, (_, index) => index)} key={(index) => index}>
        {(index) => (
          <View class={`flex-row items-center ${look()[isNarrow() ? "narrow" : "height"]} ${look().row}`} style={props.inset === undefined ? undefined : { paddingLeft: props.inset }}>
            <If when={props.icon !== false}><SkeletonIcon /></If>
            <SkeletonBar class={`h-2.5 ${rowWidths[index() % rowWidths.length]}`} fill="soft" />
          </View>
        )}
      </Each>
    </Skeleton>
  );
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
