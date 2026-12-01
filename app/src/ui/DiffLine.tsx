import { View, type JSX } from "nsh";

export function DiffLine(props: { change: "add" | "del" | "same" | "hunk"; children: JSX.Element }) {
  return (
    <View
      class="w-full flex-row"
      classList={{ "bg-success/10": props.change === "add", "bg-destructive/10": props.change === "del" }}
    >
      {props.children}
    </View>
  );
}
