import { Image } from "nsh";
import { icons, type IconName } from "./icons";

export type Tone = "1" | "2" | "3" | "4" | "on-ink" | "warning" | "success" | "destructive";

export type IconProps = {
  name: IconName;
  size?: 12 | 14 | 16 | 18;
  tone?: Tone;
  hoverTone?: "1" | "2";
  testID?: string;
};

export function Icon(props: IconProps) {
  const size = () => props.size ?? 16;
  const tone = () => props.tone ?? "3";
  return (
    <Image
      testID={props.testID}
      src={icons[props.name]}
      class="shrink-0"
      classList={{
        "size-3": size() === 12,
        "size-3.5": size() === 14,
        "size-4": size() === 16,
        "size-[18px]": size() === 18,
        "tint-fg-1": tone() === "1",
        "tint-fg-2": tone() === "2",
        "tint-fg-3": tone() === "3",
        "tint-fg-4": tone() === "4",
        "tint-on-ink": tone() === "on-ink",
        "tint-warning": tone() === "warning",
        "tint-success": tone() === "success",
        "tint-destructive": tone() === "destructive",
        "group-hover:tint-fg-1 group-selected:tint-fg-1 group-aria-expanded:tint-fg-1": props.hoverTone === "1",
        "group-hover:tint-fg-2 group-aria-expanded:tint-fg-2": props.hoverTone === "2",
      }}
    />
  );
}
