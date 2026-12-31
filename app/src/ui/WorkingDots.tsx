import { View } from "nsh";
import { breath } from "./Txt";

const DOTS = [0, 1, 2];

export function WorkingDots() {
  return (
    <View class="shrink-0 flex-row items-center gap-[3px]" testID="working-dots">
      <Each of={DOTS}>
        {(at) => <View class="size-[3px] rounded-full bg-fg-3" style={{ ...breath, animationDuration: 1500, animationDelay: at() * 200 }} />}
      </Each>
    </View>
  );
}
