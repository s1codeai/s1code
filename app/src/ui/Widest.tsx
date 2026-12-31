import { View, type JSX } from "nsh";
import { textWidth, type RulerSize, type TxtProps } from "./Txt";

const sides = { start: "items-start", center: "items-center", end: "items-end" } as const;
const leadGap = 6;

export function Widest(props: { texts: readonly string[]; align: keyof typeof sides; size?: RulerSize; weight?: TxtProps["weight"]; lead?: number; grow?: boolean; children: JSX.Element }) {
  const widest = () => Math.max(...props.texts.map((text) => textWidth(text, props.size, props.weight)));
  const lead = () => props.lead ? props.lead + leadGap : 0;
  return (
    <View class={`min-w-0 shrink ${sides[props.align]}`} classList={{ "flex-1": props.grow === true }}>
      {props.children}
      <If when={props.texts.length > 0}><View class="h-0 max-w-full" style={{ width: widest() + lead() }} /></If>
    </View>
  );
}
