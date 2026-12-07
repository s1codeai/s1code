import { View } from "nsh";

export function NavTick(props: { active: boolean; near: boolean }) {
  return (
    <View
      class="h-0.5 w-4 origin-left rounded-full transition-all duration-150 group-hover:scale-x-100 group-hover:bg-fg-1"
      classList={{
        "scale-x-[0.625] bg-fg-1": props.active,
        "scale-x-[0.375] bg-fg-3": !props.active && props.near,
        "scale-x-[0.375] bg-fg-4": !props.active && !props.near,
      }}
    />
  );
}
