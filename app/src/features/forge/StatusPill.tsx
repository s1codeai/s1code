import { openUrl, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { claimMenuFailure } from "../../ui/Menu";
import { Swap } from "../../ui/motion";
import { Pressable } from "../../ui/Pressable";
import { focusRing } from "../../ui/styles";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";

type PillTone = "success" | "destructive" | "merged" | "2" | "3";
type Pill = { icon: IconName; tone: PillTone; label: string; testID: string };

const looks: Record<PillTone, { rest: string; hover: string }> = {
  success: { rest: "bg-success/12", hover: "hover:bg-success/20 aria-expanded:bg-success/20" },
  destructive: { rest: "bg-destructive/12", hover: "hover:bg-destructive/20 aria-expanded:bg-destructive/20" },
  merged: { rest: "bg-merged/12", hover: "hover:bg-merged/20 aria-expanded:bg-merged/20" },
  "2": { rest: "bg-surface-3", hover: "hover:bg-surface-4 aria-expanded:bg-surface-4" },
  "3": { rest: "bg-surface-3", hover: "hover:bg-surface-4 aria-expanded:bg-surface-4" },
};
const frame = "h-[22px] shrink-0 flex-row items-center gap-1 rounded-full pl-1.5";

function PillBody(props: { icon: IconName; tone: PillTone; label: string }) {
  return <>
    <Icon name={props.icon} size={14} tone={props.tone} />
    <Txt size="small" weight="medium" tone={props.tone === "3" ? "2" : props.tone}>{props.label}</Txt>
  </>;
}

export function StatusPill(props: Pill) {
  return <Swap value={props.label}>
    <View testID={props.testID} class={`${frame} pr-2 ${looks[props.tone].rest}`}><PillBody {...props} /></View>
  </Swap>;
}

export function StatusPillTrigger(props: Pill & { tooltip?: JSX.Element }) {
  const refused = claimMenuFailure();
  const reason = () => refused?.text();
  return <View testID={props.testID} accessibilityLabel={props.label} accessibilityDescription={reason()}
    tooltip={reason() ? <Tip label={reason() ?? ""} placement="top" /> : props.tooltip}
    class={`${frame} pr-1.5 ${focusRing} ${looks[props.tone].rest} ${looks[props.tone].hover}`}>
    <PillBody icon={reason() ? "alert-circle" : props.icon} tone={reason() ? "destructive" : props.tone} label={props.label} />
    <Icon name="chevron-down" size={12} tone={props.tone} />
  </View>;
}

export function ForgeReference(props: { url: string; repository: string; number: string; testID: string }) {
  return <Pressable shape="link" opensUrl label={t("pr.openOnGitHub")} testID={props.testID}
    tooltip={<Tip label={t("pr.openOnGitHub")} detail={props.repository} />} onPress={() => { if (/^https?:\/\//i.test(props.url)) void openUrl(props.url); }}>
    <View class="min-w-0 shrink flex-row items-center gap-1.5">
      <Txt size="small" tone="3" hoverTone="2" lines={1} shrink>{props.repository}</Txt>
      <Txt size="small" weight="medium" tone="2" tabular>{props.number}</Txt>
    </View>
  </Pressable>;
}
