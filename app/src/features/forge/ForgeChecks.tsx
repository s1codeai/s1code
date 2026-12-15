import { computed, View } from "nsh";
import { t } from "nsh/i18n";
import { snapshotResource } from "../../lib/snapshot";
import { loadForgePullRequest, recentPullRequest } from "../../store/forge";
import { isOnline } from "../../store/session";
import type { ForgeEntryView, PullRequestChecksState } from "../../store/types";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { InteractiveHoverCard } from "../../ui/InteractiveHoverCard";
import { hoverWidth } from "../../ui/layout";
import { Txt } from "../../ui/Txt";
import { failureMessage } from "./failures";
import { repairPullRequest } from "./handoff";
import { checksSummary, PullRequestRows } from "./PullRequestContent";

export const checksAppearance = {
  passing: { icon: "check-circle", tone: "success", label: () => t("forge.checksPassed") },
  failing: { icon: "alert-circle", tone: "destructive", label: () => t("forge.checksFailed") },
  pending: { icon: "pending", tone: "warning", label: () => t("forge.checksPending") },
} as const;

export function ForgeChecks(props: { row: ForgeEntryView; status: PullRequestChecksState }) {
  const style = () => checksAppearance[props.status];
  return <InteractiveHoverCard label={style().label()} testID="forge-row-checks" cardID="forge-checks-popover"
    placement="bottom" align="start" offset={2} delay={180} maxHeight={190} hoverCorridor trigger={
      <View class="size-4 items-center justify-center"><Icon name={style().icon} size={14} tone={style().tone} /></View>
    }>
    {(_, first) => <RowChecks row={props.row} label={style().label()} first={first} />}
  </InteractiveHoverCard>;
}

function RowChecks(props: { row: ForgeEntryView; label: string; first: Parameters<typeof Button>[0]["buttonRef"] }) {
  const online = () => isOnline(props.row.target.envId);
  const source = computed(() => online() ? JSON.stringify([props.row.target, "checks", props.row.headSha, props.row.updatedAt]) : null);
  const data = snapshotResource(source, recentPullRequest, (key) => loadForgePullRequest(props.row.target, "checks", undefined, key));
  const summary = () => {
    const checks = data()?.panel?.checks;
    if (!checks) return props.label;
    if (checks.length && checks.every(({ status }) => status === "success")) return t("forge.checksPassed");
    return checksSummary(checks);
  };
  const unavailable = () => {
    if (!online()) return t("pr.offline");
    if (data.loading()) return t("forge.loadingChecks");
    const result = data();
    return result ? failureMessage(result, props.row.target) : t("pr.loadFailed");
  };
  return <View class="gap-1 p-3" style={{ width: hoverWidth(320) }}>
    <Txt weight="medium">{summary()}</Txt>
    <If when={data()?.panel} else={
      <View class="gap-1">
        <Txt tone="3" size="small">{unavailable()}</Txt>
        <If when={online() && !data.loading()}><Button buttonRef={props.first} label={t("forge.retry")} onPress={() => data.refetch()} /></If>
      </View>
    }>
      {(panel) => <PullRequestRows section="checks" panel={panel()}
        onFixCheck={panel().headSha && online() ? (check) => repairPullRequest(props.row.target, props.row.url, panel(), { check }) : undefined} />}
    </If>
  </View>;
}
