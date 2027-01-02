import { Image, View, type AnimatedValue, type ViewStyle } from "nsh";
import { isAvailable } from "nsh/desktop";
import type { WorkstreamLookView } from "../store/types";
import { playedCycle } from "./motion";
import { PickBadge, pickOf } from "./PickIcon";
import { partSource, pickMotions, trackOf, type MotionPart, type PickMotion, type Pose } from "./pickMotions";
import { classes, tintTone } from "./styles";

const stage = isAvailable ? { unit: 28 / 16, size: "size-7", place: "-left-0.5 -top-0.5 scale-50" } : { unit: 14 / 16, size: "size-3.5", place: "left-[5px] top-[5px]" };
const center: [number, number] = [8, 8];

function partStyle(part: MotionPart, at: AnimatedValue): ViewStyle {
  const bound = (channel: keyof Pose, scale?: number) => {
    const track = trackOf(part, channel, scale);
    return track && at.interpolate(track);
  };
  const x = bound("x", stage.unit);
  const y = bound("y", stage.unit);
  const turn = bound("turn");
  const wide = bound("wide");
  const tall = bound("tall");
  const swing = bound("swing");
  const [left, top] = part.about ?? center;
  return {
    opacity: bound("fade"),
    transformOrigin: [left * stage.unit, top * stage.unit],
    transform: [
      ...(x ? [{ translateX: x }] : []),
      ...(y ? [{ translateY: y }] : []),
      ...(turn ? [{ rotate: turn }] : []),
      ...(wide ? [{ scaleX: wide }] : []),
      ...(tall ? [{ scaleY: tall }] : []),
      ...(part.tilt ? [{ scaleY: 1 / Math.cos(part.tilt * Math.PI / 180) }, { rotateX: part.tilt }] : []),
      ...(swing ? [{ rotateY: swing }] : []),
    ],
  };
}

function Part(props: { part: MotionPart; clip: PickMotion["clip"]; at: AnimatedValue }) {
  const { part, clip, at } = props;
  const drawn = (left: number, top: number) => (
    <Image src={partSource(part)} class={classes("absolute", stage.size, tintTone["on-ink"])} style={{ ...partStyle(part, at), left, top }} />
  );
  if (!part.clipped || !clip) return drawn(0, 0);
  const [x, y, width, height] = clip;
  const edge = (side: number) => Math.round(side * stage.unit);
  const [left, top] = [edge(x), edge(y)];
  return <View class="absolute overflow-hidden" style={{ left, top, width: edge(x + width) - left, height: edge(y + height) - top }}>{drawn(-left, -top)}</View>;
}

function MovingBadge(props: { look: WorkstreamLookView; beat: string; motion: PickMotion }) {
  const { motion } = props;
  const { at, playing } = playedCycle(() => props.beat, motion);
  return (
    <PickBadge look={props.look} size={24} covered={playing()}>
      <View class={`pointer-events-none absolute ${stage.place} ${stage.size}`} classList={{ "opacity-0": !playing() }} accessibilityElementsHidden>
        {motion.parts.map((part) => <Part part={part} clip={motion.clip} at={at} />)}
      </View>
    </PickBadge>
  );
}

export function WorkingBadge(props: { look: WorkstreamLookView; beat: string }) {
  return (
    <Each of={[pickOf(props.look.icon)]} key={(name) => name}>
      {(name) => <MovingBadge look={props.look} beat={props.beat} motion={pickMotions[name()]} />}
    </Each>
  );
}
