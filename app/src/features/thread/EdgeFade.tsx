import { View } from "nsh";

export function EdgeFade(props: { edge: "top" | "bottom"; visible: boolean; tall?: boolean; testID?: string }) {
  return (
    <View
      testID={props.testID}
      class="absolute left-0 right-3 z-10 pointer-events-none transition-opacity duration-90"
      classList={{
        "h-12": props.tall !== true,
        "h-20": props.tall === true,
        "top-0 bg-linear-to-b from-background from-10% via-background/65 via-45% to-background/0": props.edge === "top",
        "bottom-0 bg-linear-to-t from-background from-10% via-background/65 via-45% to-background/0": props.edge === "bottom",
        "opacity-0": !props.visible,
      }}
    />
  );
}
