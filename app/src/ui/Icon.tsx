import { Image } from "nsh";
import { icons, microIcons, type IconName, type MicroIconName } from "./icons";
import { classes, iconSize, tintTone, type Tone } from "./styles";

type IconLook = {
  tone?: Tone;
  color?: string;
  hoverTone?: "1" | "2" | "reference";
  testID?: string;
};

export type IconProps = IconLook & ({ name: IconName; size?: 14 | 16 | 18 } | { name: MicroIconName; size: 12 });

const hoverTints: Record<NonNullable<IconLook["hoverTone"]>, string> = {
  "1": "group-selected:tint-fg-1",
  "2": "group-selected:tint-fg-2",
  reference: "group-hover:tint-reference",
};

export function Icon(props: IconProps) {
  return (
    <Image
      testID={props.testID}
      style={props.color ? { tintColor: props.color } : undefined}
      src={props.size === 12 ? microIcons[props.name] : icons[props.name]}
      class={classes("shrink-0", iconSize[props.size ?? 16], tintTone[props.tone ?? "3"], props.hoverTone && hoverTints[props.hoverTone])}
    />
  );
}
