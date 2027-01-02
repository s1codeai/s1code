import { View } from "nsh";
import { control, corner } from "./control";
import { Icon } from "./Icon";

export function PlayMark() {
  return (
    <View class={`items-center justify-center bg-black/50 pl-0.5 ${control[36].square} ${corner.round}`}>
      <Icon name="play" size={18} tone="on-material" />
    </View>
  );
}
