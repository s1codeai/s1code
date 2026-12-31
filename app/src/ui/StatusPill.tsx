import { View, type JSX } from "nsh";
import { control, corner } from "./control";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { claimMenuFailure } from "./Menu";
import { Swap } from "./motion";
import { focusRing } from "./styles";
import { Tip } from "./Tip";
import { Txt } from "./Txt";

type PillTone = "success" | "destructive" | "merged" | "2" | "3";
type Pill = { icon: IconName; tone: PillTone; label: string; testID: string };

const looks: Record<PillTone, { rest: string; hover: string }> = {
  success: { rest: "bg-success/12", hover: "hover:bg-success/20 aria-expanded:bg-success/20" },
  destructive: { rest: "bg-destructive/12", hover: "hover:bg-destructive/20 aria-expanded:bg-destructive/20" },
  merged: { rest: "bg-merged/12", hover: "hover:bg-merged/20 aria-expanded:bg-merged/20" },
  "2": { rest: "bg-surface-3", hover: "hover:bg-surface-4 aria-expanded:bg-surface-4" },
  "3": { rest: "bg-surface-3", hover: "hover:bg-surface-4 aria-expanded:bg-surface-4" },
};
const frame = `shrink-0 flex-row items-center gap-1 pl-2 ${control[24].height} ${corner.round}`;

function PillBody(props: { icon: IconName; tone: PillTone; label: string }) {
  return <>
    <Icon name={props.icon} size={14} tone={props.tone} />
    <Txt size="small" weight="medium" tone={props.tone === "3" ? "2" : props.tone}>{props.label}</Txt>
  </>;
}

export function StatusPill(props: Pill) {
  return <Swap value={props.label}>
    <View testID={props.testID} class={`${frame} pr-2.5 ${looks[props.tone].rest}`}><PillBody {...props} /></View>
  </Swap>;
}

export function StatusPillTrigger(props: Pill & { tooltip?: JSX.Element }) {
  const refused = claimMenuFailure();
  const reason = () => refused?.text();
  return <View testID={props.testID} accessibilityLabel={props.label} accessibilityDescription={reason()}
    tooltip={reason() ? <Tip label={reason() ?? ""} placement="top" /> : props.tooltip}
    class={`${frame} pr-2 ${focusRing} ${looks[props.tone].rest} ${looks[props.tone].hover}`}>
    <PillBody icon={reason() ? "alert-circle" : props.icon} tone={reason() ? "destructive" : props.tone} label={props.label} />
    <Icon name="chevron-down" size={12} tone={props.tone} />
  </View>;
}
