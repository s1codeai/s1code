import { computed, View } from "nsh";
import { t } from "nsh/i18n";
import { snapshotResource } from "../../lib/snapshot";
import { loadForgePullRequest, recentPullRequest } from "../../store/forge";
import { isOnline } from "../../store/session";
import type { ForgeEntryView, PullRequestChecksState } from "../../store/types";
import { Button } from "../../ui/Button";
import { InteractiveHoverCard } from "../../ui/InteractiveHoverCard";
import { markHover, type Tone } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { failureMessage } from "./failures";
import { repairPullRequest } from "./handoff";
import { CheckRows, checksSummary } from "./PullRequestContent";
import { awaitsChecks, usePanelPolling } from "./pullRequestReads";

const checksLabel: Record<PullRequestChecksState, () => string> = {
  passing: () => t("forge.checksPassed"), failing: () => t("forge.checksFailed"), pending: () => t("forge.checksPending"),
};

export function ForgeChecks(props: { row: ForgeEntryView; status: PullRequestChecksState; text: string; tone: Tone; onPress: () => void }) {
  const label = () => checksLabel[props.status]();
  return <InteractiveHoverCard label={label()} size="large" testID="forge-row-checks" cardID="forge-checks-popover"
    placement="bottom" align="start" offset={2} delay={180} maxHeight={190} hoverCorridor onPointerPress={props.onPress} triggerClass={`min-w-0 max-w-full shrink self-start p-0.5 ${markHover}`} trigger={
      <Txt size="small" tone={props.tone} lines={1} shrink>{props.text}</Txt>
    }>
    {(_, first) => <RowChecks row={props.row} label={label()} first={first} />}
  </InteractiveHoverCard>;
}

function RowChecks(props: { row: ForgeEntryView; label: string; first: Parameters<typeof Button>[0]["buttonRef"] }) {
  const online = () => isOnline(props.row.target.envId);
  const source = computed(() => online() ? JSON.stringify([props.row.target, "checks", props.row.headSha, props.row.updatedAt]) : null);
  const data = snapshotResource(source, recentPullRequest, (key) => loadForgePullRequest(props.row.target, "checks", undefined, key));
  usePanelPolling({ enabled: () => online() && props.row.pullRequestState === "open", waiting: () => awaitsChecks(data()?.panel ?? undefined), loading: data.loading,
    read: () => data.refetch() });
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
  return <View class="gap-1 p-3">
    <Txt weight="medium">{summary()}</Txt>
    <If when={data()?.panel} else={
      <View class="gap-1">
        <Txt tone="3" size="small">{unavailable()}</Txt>
        <If when={online() && !data.loading()}><Button buttonRef={props.first} label={t("forge.retry")} onPress={() => data.refetch()} /></If>
      </View>
    }>
      {(panel) => <CheckRows panel={panel()}
        onFixCheck={panel().headSha && online() ? (check) => repairPullRequest(props.row.target, props.row.url, panel(), { check }) : undefined} />}
    </If>
  </View>;
}
