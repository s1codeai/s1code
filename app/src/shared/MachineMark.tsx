import { View } from "nsh";
import { clamp } from "../lib/collections";
import { LOCAL } from "../store/session";
import { Icon } from "../ui/Icon";
import { animatedValue, loopedValue, motionEnabled } from "../ui/motion";

const SIZE = 14;
const RISE_MS = 1_600;

export function MachineMark(props: { envId: string; percent?: number }) {
  const name = () => props.envId === LOCAL ? "laptop" : "cloud";
  const measured = () => props.percent !== undefined;
  const level = animatedValue(() => SIZE * (1 - clamp((props.percent ?? 0) / 100, 0, 1)), measured);
  const wave = loopedValue(() => !measured(), 2, RISE_MS).interpolate({ inputRange: [0, 2], outputRange: [SIZE, -SIZE] });
  const lift = () => {
    if (measured()) return level;
    return motionEnabled() ? wave : 0;
  };
  const counter = () => {
    const by = lift();
    return typeof by === "number" ? -by : by.mul(-1);
  };
  return (
    <View testID="machine-mark" class="relative size-3.5 shrink-0" accessibilityElementsHidden>
      <Icon name={name()} size={SIZE} tone="4" />
      <View class="absolute inset-0 overflow-hidden" style={{ transform: [{ translateY: lift() }] }}>
        <View style={{ transform: [{ translateY: counter() }] }}>
          <Icon name={name()} size={SIZE} tone="1" />
        </View>
      </View>
    </View>
  );
}
