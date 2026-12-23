import { View } from "nsh";

export function SideVeil(props: { shown: boolean; width: number; right: number; top?: number; testID?: string }) {
  return (
    <View testID={props.testID} accessibilityElementsHidden
      class="pointer-events-none absolute bottom-0 left-0 z-10 flex-row justify-end overflow-hidden transition-opacity duration-150 ease-out"
      classList={{ "opacity-0": !props.shown }} style={{ top: props.top ?? 0, right: props.right }}>
      <View class="w-11 shrink-0 bg-linear-to-r from-background/0 via-background/20 to-background/55" />
      <View class="w-7 shrink-0 bg-linear-to-r from-background/55 via-background/85 to-background" />
      <View class="shrink-0 bg-background" style={{ width: props.width }} />
    </View>
  );
}
