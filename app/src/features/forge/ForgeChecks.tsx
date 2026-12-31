import { computed, View } from "nsh";
import { t } from "nsh/i18n";
import { snapshotResource } from "../../lib/snapshot";
import { loadForgePullRequest, recentPullRequest } from "../../store/forge";
import { isOnline } from "../../store/session";
import type { ForgeEntryView, PullRequestChecksState } from "../../store/types";
import { Button } from "../../ui/Button";
import { InteractiveHoverCard } from "../../ui/InteractiveHoverCard";
import { SkeletonRows } from "../../ui/Skeleton";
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
    placement="bottom" align="start" offset={2} maxHeight={190} onPointerPress={props.onPress} triggerClass={`min-w-0 max-w-full shrink self-start p-0.5 ${markHover}`} trigger={
      <Txt size="small" tone={props.tone} lines={1} shrink>{props.text}</Txt>
    }>
    {(_, first) => <RowChecks row={props.row} label={label()} first={first} />}
  </InteractiveHoverCard>;
}

function RowChecks(props: { row: ForgeEntryView; label: string; first: Parameters<typeof Button>[0]["buttonRef"] }) {
  const online = () => isOnline(props.row.target.envId);
  const source = computed(() => JSON.stringify([props.row.target, "checks", props.row.headSha, props.row.updatedAt]));
  const data = snapshotResource(source, recentPullRequest, (key) => loadForgePullRequest(props.row.target, "checks", undefined, key), { online });
  usePanelPolling({ enabled: () => online() && props.row.pullRequestState === "open", waiting: () => awaitsChecks(data()?.panel ?? undefined), loading: data.loading,
    read: () => data.refetch() });
  const summary = () => {
    const checks = data()?.panel?.checks;
    if (!checks) return props.label;
    if (checks.length && checks.every(({ status }) => status === "success")) return t("forge.checksPassed");
    return checksSummary(checks);
  };
  const problem = () => {
    if (!online()) return t("pr.offline");
    if (data.error()) return t("pr.loadFailed");
    const result = data();
    return result ? failureMessage(result, props.row.target) : undefined;
  };
  return <View class="gap-1 p-3">
    <Txt weight="medium">{summary()}</Txt>
    <View class="min-h-27">
      <If when={data()?.panel} else={
        <If when={problem()} else={<SkeletonRows look="line" count={4} label={t("forge.loadingChecks")} testID="forge-checks-loading" />}>
          {(text) => <View class="items-start gap-1">
            <Txt tone="3" size="small">{text()}</Txt>
            <If when={online()}><Button buttonRef={props.first} label={t("forge.retry")} busy={data.loading()} onPress={() => data.refetch()} /></If>
          </View>}
        </If>
      }>
        {(panel) => <CheckRows panel={panel()}
          onFixCheck={panel().headSha && online() ? (check) => repairPullRequest(props.row.target, props.row.url, panel(), { check }) : undefined} />}
      </If>
    </View>
  </View>;
}
