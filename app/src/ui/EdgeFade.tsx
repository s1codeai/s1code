import { View } from "nsh";

export function EdgeFade(props: { edge: "top" | "bottom"; visible: boolean; testID?: string }) {
  return (
    <View
      testID={props.testID}
      class="absolute inset-x-0 h-7 transition-opacity duration-150"
      classList={{
        "top-0 bg-linear-to-b from-background to-background/0": props.edge === "top",
        "bottom-0 bg-linear-to-t from-background to-background/0": props.edge === "bottom",
        "opacity-0": !props.visible,
      }}
      style={{ pointerEvents: "none" }}
    />
  );
}
