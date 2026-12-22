import { createMotion, token, untracked, View, type MotionSpec } from "nsh";
import { watch } from "../lib/reactive";
import { corner } from "./control";
import { motionEnabled } from "./motion";
import { Tip } from "./Tip";
import { Txt } from "./Txt";

const accents = [
  { edge: "border-pick-blue bg-pick-blue/10", chip: "bg-pick-blue/15", ink: "pick-blue-ink", label: "bg-pick-action" },
  { edge: "border-pick-teal bg-pick-teal/10", chip: "bg-pick-teal/15", ink: "pick-teal-ink", label: "bg-pick-teal" },
  { edge: "border-pick-rose bg-pick-rose/10", chip: "bg-pick-rose/15", ink: "pick-rose-ink", label: "bg-pick-rose" },
  { edge: "border-pick-red bg-pick-red/10", chip: "bg-pick-red/15", ink: "pick-red-ink", label: "bg-pick-red" },
  { edge: "border-pick-amber bg-pick-amber/10", chip: "bg-pick-amber/15", ink: "pick-amber-ink", label: "bg-pick-amber" },
  { edge: "border-pick-violet bg-pick-violet/10", chip: "bg-pick-violet/15", ink: "pick-violet-ink", label: "bg-pick-violet" },
] as const;

export const annotationColors = () => [token("pick-action"), token("pick-teal"), token("pick-rose"), token("pick-red"), token("pick-amber"), token("pick-violet")];

const pickAccent = (tint: number) => accents[tint % accents.length] ?? accents[0];

export function AnnotationChip(props: { tint: number; label: string; name: string; selector: string; testID: string; measure: (width: number) => void }) {
  const color = () => pickAccent(props.tint);
  return <View testID={props.testID} class={`mx-0.5 h-5 max-w-[116px] flex-row items-center px-2 ${corner.glyph} ${color().chip}`}
    onLayout={({ bounds }) => props.measure(bounds.size.width)}
    accessibilityLabel={props.name} tooltip={<Tip label={props.name} detail={props.selector} />}>
    <Txt size="ui" color={token(color().ink)} lines={1} shrink>{props.label}</Txt>
  </View>;
}

const bounce: MotionSpec = {
  duration: 460, easing: "easeInOut",
  keyframes: { translateY: [{ value: 0 }, { value: -5, offset: 0.33 }, { value: 1, offset: 0.73 }, { value: 0 }] },
};

export function AnnotationCount(props: { count: number }) {
  const motion = createMotion();
  let previous = untracked(() => props.count);
  watch(() => props.count, (count) => {
    if (count > previous && motionEnabled()) void motion.play(bounce);
    previous = count;
  });
  return <View class="h-4 min-w-4 shrink-0 items-center justify-center rounded-full bg-on-material/25 px-0.5"
    testID="browser-note-count" style={motion.style}>
    <Txt tone="on-material" size="kbd" tabular weight="medium">{props.count}</Txt>
  </View>;
}

export function AnnotationHint(props: { label: string; compact: boolean }) {
  return <View class="min-w-0 flex-1 shrink">
    <Txt color={token("pick-blue-ink")} size={props.compact ? "small" : "nav"} lines={1}>{props.label}</Txt>
  </View>;
}
