import { createMotion, View, type MotionSpec } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { control, corner, rowSlot } from "./control";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { isNarrow } from "./layout";
import { arriving, moving } from "./motion";
import { classes, focusRing, pressScale } from "./styles";
import { Tip } from "./Tip";

export type Thumb = "up" | "down";

type Gesture = { rest: IconName; on: IconName; wrist: string; hand: MotionSpec; sparks: boolean };

const gestures: Record<Thumb, Gesture> = {
  up: {
    rest: "thumb-up",
    on: "thumb-up-on",
    wrist: "20% 64%",
    sparks: true,
    hand: {
      duration: 520,
      keyframes: [
        { offset: 0, rotate: 0, scale: 1, easing: "easeOut" },
        { offset: 0.14, rotate: 8, scale: 0.84, easing: "easeOut" },
        { offset: 0.42, rotate: -16, scale: 1.14, easing: "easeInOut" },
        { offset: 0.72, rotate: 4, scale: 0.98, easing: "easeInOut" },
        { offset: 1, rotate: 0, scale: 1 },
      ],
    },
  },
  down: {
    rest: "thumb-down",
    on: "thumb-down-on",
    wrist: "80% 36%",
    sparks: false,
    hand: {
      duration: 420,
      keyframes: [
        { offset: 0, rotate: 0, translateY: 0, scale: 1, easing: "easeOut" },
        { offset: 0.16, rotate: 6, translateY: -1, scale: 0.9, easing: "easeOut" },
        { offset: 0.48, rotate: -14, translateY: 2.5, scale: 1.06, easing: "easeInOut" },
        { offset: 1, rotate: 0, translateY: 0, scale: 1 },
      ],
    },
  },
};

const letGo: MotionSpec = { duration: 160, easing: "easeOut", keyframes: { scale: [1, 0.9, 1] } };
const fillIn: MotionSpec = { duration: 180, easing: "easeOut", keyframes: { scale: [0.75, 1] } };

const angles = [-90, -30, 30, 90, 150, 210];

function flight(angle: number): MotionSpec {
  const x = Math.cos((angle * Math.PI) / 180);
  const y = Math.sin((angle * Math.PI) / 180);
  return {
    duration: 420,
    delay: 130,
    keyframes: [
      { offset: 0, translateX: x * 9, translateY: y * 9, scale: 0.4, opacity: 0, easing: "easeOut" },
      { offset: 0.2, translateX: x * 13, translateY: y * 13, scale: 1, opacity: 0.9, easing: "easeOut" },
      { offset: 0.55, translateX: x * 17, translateY: y * 17, scale: 1, opacity: 0.8, easing: "easeOut" },
      { offset: 1, translateX: x * 18, translateY: y * 18, scale: 0, opacity: 0 },
    ],
  };
}

export function ThumbButton(props: { thumb: Thumb; on: boolean; label: string; testID?: string; onPress: () => void }) {
  const slot = rowSlot();
  const gesture = () => gestures[props.thumb];
  const hand = createMotion();
  const ink = createMotion();
  const sparks = angles.map((angle) => ({ motion: createMotion({ initial: { opacity: 0 } }), flight: flight(angle) }));
  arriving(() => props.on, () => true, () => {
    if (!moving()) return;
    void hand.play(props.on ? gesture().hand : letGo);
    if (!props.on) return;
    void ink.play(fillIn);
    if (gesture().sparks) for (const spark of sparks) void spark.motion.play(spark.flight);
  });
  return (
    <BaseButton testID={props.testID} selected={props.on} accessibilityLabel={props.label} tooltip={<Tip label={props.label} placement="top" />}
      hitSlop={slot.hitSlop(isNarrow() ? 8 : 0)} onPress={props.onPress}
      class={classes("group relative shrink-0 items-center justify-center hover:bg-surface-2", focusRing, pressScale, control[28].square, control[28].corner)}>
      <View class="pointer-events-none absolute inset-0 items-center justify-center">
        {sparks.map((spark) => <View class={`absolute size-0.75 bg-fg-1 ${corner.round}`} style={spark.motion.style} />)}
      </View>
      <View class="relative" style={{ ...hand.style, transformOrigin: gesture().wrist }}>
        <Icon name={gesture().rest} size={16} tone={props.on ? "1" : "3"} hoverTone="1" />
        <View class="pointer-events-none absolute inset-0 transition-opacity duration-90 ease-out" classList={{ "opacity-0": !props.on }}>
          <View style={ink.style}><Icon name={gesture().on} size={16} tone="1" /></View>
        </View>
      </View>
    </BaseButton>
  );
}
