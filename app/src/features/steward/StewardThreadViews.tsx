import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatStamp, tn } from "../../i18n/format";
import { task } from "../../lib/reactive";
import { failureText } from "../../shared/failures";
import { reportAsync } from "../../shared/feedback";
import { isOnline } from "../../store/session";
import {
  approveStewardProposal,
  cachedProposal,
  cachedStewardState,
  dismissStewardProposal,
  openStewardDialog,
  runStewardPatrol,
  snoozeStewardProposal,
  stewardOf,
  watchStewardProject,
} from "../../store/steward";
import type { StewardBriefingEntryView, StewardStatusView, ThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Glyph } from "../../ui/Glyph";
import { Icon } from "../../ui/Icon";
import { columnWidth } from "../../ui/layout";
import { panel } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { prefs } from "../settings/prefs";
import { scopedTestId, ThreadScopeContext } from "../thread/scope";
import { StewardRuleSetup } from "./StewardRuleSetup";
import {
  isActionableProposal,
  jumpToThread,
  proposalActionMeta,
  proposalFormatters,
  proposalStatusMeta,
  proposalTargetThreads,
  reportScheduleSummary,
  stewardStatusMeta,
} from "./stewardPresentation";

const SNOOZE_MS = 24 * 60 * 60 * 1000;

export function StewardStatusBar(props: { thread: ThreadView; gutter: number }) {
  watchStewardProject(() => props.thread.envId, () => props.thread.projectId);
  const summary = () => stewardOf(props.thread.envId, props.thread.projectId);
  const record = () => cachedStewardState(props.thread.envId, props.thread.projectId)?.record;
  const online = () => isOnline(props.thread.envId);
  const status = (): StewardStatusView => summary()?.status ?? record()?.status ?? "disabled";
  const enabled = () => summary()?.enabled ?? record()?.enabled ?? false;
  const openCount = () => summary()?.openProposalCount ?? record()?.openProposalCount ?? 0;

  const scan = task(() => reportAsync(runStewardPatrol(props.thread.envId, props.thread.projectId)));

  const statusLine = () => {
    if (!enabled()) {
      return `${stewardStatusMeta.disabled.label()} · ${t("steward.statusBar.setupHint")}`;
    }
    const scheduleText = reportScheduleSummary(record()?.reportSchedule);
    const watchCount = record()?.watchCategories.length ?? 6;
    const attention = openCount() > 0
      ? tn("steward.openCount", openCount())
      : stewardStatusMeta[status()].label();
    return `${scheduleText} · ${t("steward.statusBar.watchingCount", { count: watchCount })} · ${attention}`;
  };

  return (
    <View testID="steward-status-bar" class="w-full shrink-0 border-b border-line-1 bg-surface-1 py-1.5">
      <View
        class="w-full flex-row items-center justify-between gap-2 self-center"
        style={{ maxWidth: columnWidth, paddingHorizontal: props.gutter }}
      >
        <View class="min-w-0 flex-1 flex-row items-center gap-1.5">
          <Glyph kind={stewardStatusMeta[status()].glyph} />
          <Txt size="small" tone="2" lines={1} shrink>
            {statusLine()}
          </Txt>
        </View>
        <View class="shrink-0 flex-row items-center gap-1.5">
          <Button
            testID="steward-status-edit"
            label={t("steward.statusBar.editRules")}
            variant="ghost"
            onPress={() => openStewardDialog(props.thread.envId, props.thread.projectId)}
          />
          <Button
            testID="steward-status-scan"
            label={t("steward.runPatrol")}
            icon="refresh"
            variant="outline"
            busy={scan.busy() || status() === "patrolling"}
            disabled={!online() || scan.busy() || status() === "patrolling"}
            onPress={() => void scan()}
          />
        </View>
      </View>
    </View>
  );
}

export function StewardOnboardingCard(props: { thread: ThreadView }) {
  watchStewardProject(() => props.thread.envId, () => props.thread.projectId);
  const record = () => cachedStewardState(props.thread.envId, props.thread.projectId)?.record;
  const online = () => isOnline(props.thread.envId);
  const error = signal<string | null>(null);

  return (
    <View testID="steward-onboarding-card" class={`w-full gap-3 p-4 ${panel}`}>
      <View class="flex-row items-start gap-2.5">
        <View class="pt-0.5">
          <Icon name="shield" size={18} tone="2" />
        </View>
        <View class="min-w-0 flex-1 gap-0.5">
          <Txt size="title" weight="semibold">
            {t("steward.onboarding.title")}
          </Txt>
          <Txt size="small" tone="3">
            {t("steward.onboarding.subtitle")}
          </Txt>
        </View>
      </View>
      <If when={error()}>
        {(message) => (
          <View testID="steward-onboarding-error" class="rounded-(--radius-row) bg-destructive/10 px-2.5 py-2">
            <Txt size="small" tone="destructive">{message()}</Txt>
          </View>
        )}
      </If>
      <StewardRuleSetup
        envId={props.thread.envId}
        projectId={props.thread.projectId}
        initialInstruction={record()?.instruction}
        online={online()}
        busy={false}
        presetBehavior="apply"
        applyLabel={t("steward.setup.apply")}
        testIDPrefix="steward-onboarding"
        onError={error.set}
      />
    </View>
  );
}

function BriefingEntryRow(props: {
  envId: string;
  projectId: string;
  entry: StewardBriefingEntryView;
  online: boolean;
  onError: (message: string | null) => void;
}) {
  const scope = ThreadScopeContext();
  const live = () => cachedProposal(props.envId, props.projectId, props.entry.proposalId);
  const status = () => live()?.status ?? "open";
  const info = () => proposalFormatters[props.entry.payload.payloadKind](props.entry.payload);
  const actionMeta = () => proposalActionMeta[props.entry.actionKind];
  const targets = () => proposalTargetThreads({
    ...props.entry.payload,
    childThreadId: live()?.childThreadId,
  });
  const actionable = () => isActionableProposal(status());
  const act = task(async (run: () => Promise<{ ok: boolean; code?: import("../../store/types").FailureCode | null }>) => {
    props.onError(null);
    const result = await run();
    if (!result.ok) props.onError(failureText(result.code));
  });
  const extraOverlapCount = () => {
    const total = info().totalOverlapFiles;
    const shown = info().samplePaths.length;
    return total !== undefined && total > shown ? total - shown : 0;
  };
  const targetLabel = (title: string | undefined, count: number) =>
    count > 1 && title ? t("steward.proposal.openNamedThread", { title }) : t("steward.proposal.openThread");

  return (
    <View
      testID={scopedTestId(scope, `steward-briefing-entry-${props.entry.proposalId}`)}
      class="gap-2 rounded-(--radius-row) border border-line-1 bg-surface-1 px-3 py-2.5"
    >
      <View class="flex-row items-start justify-between gap-2">
        <View class="min-w-0 flex-1 flex-row items-start gap-2">
          <View class="pt-0.5">
            <Icon name={info().icon} size={14} tone="3" />
          </View>
          <View class="min-w-0 flex-1 gap-0.5">
            <Txt weight="medium" lines={2}>
              {info().title}
            </Txt>
            <Txt size="small" tone="3" lines={2}>
              {info().detail}
            </Txt>
          </View>
        </View>
        <If when={live() && status() !== "open"}>
          <View class="shrink-0 rounded-full bg-surface-2 px-2 py-0.5">
            <Txt size="small" tone={proposalStatusMeta[status()].tone}>
              {proposalStatusMeta[status()].label()}
            </Txt>
          </View>
        </If>
      </View>
      <If when={info().samplePaths.length > 0}>
        <View class="flex-row flex-wrap items-center gap-1 pl-5">
          <Each of={info().samplePaths} key={(path) => path}>
            {(path) => (
              <View class="rounded-(--radius-row) bg-surface-2 px-1.5 py-0.5">
                <Txt size="kbd" tone="3" lines={1}>{path()}</Txt>
              </View>
            )}
          </Each>
          <If when={extraOverlapCount() > 0}>
            <Txt size="kbd" tone="4">{t("steward.setup.morePaths", { count: extraOverlapCount() })}</Txt>
          </If>
        </View>
      </If>
      <View class="flex-row flex-wrap items-center justify-end gap-1.5">
        <Each of={targets()} key={(target) => target.threadId}>
          {(target) => (
            <Button
              testID={scopedTestId(
                scope,
                targets().length === 1
                  ? `steward-briefing-open-${props.entry.proposalId}`
                  : `steward-briefing-open-${props.entry.proposalId}-${target().threadId}`,
              )}
              label={targetLabel(target().title, targets().length)}
              icon="chat"
              variant={actionMeta().isActivity ? "solid" : "outline"}
              onPress={() => jumpToThread(props.envId, target().threadId)}
            />
          )}
        </Each>
        <If when={actionable()}>
          <If when={!actionMeta().isActivity}>
            <Button
              testID={scopedTestId(scope, `steward-briefing-approve-${props.entry.proposalId}`)}
              label={actionMeta().primaryAction()}
              variant="solid"
              busy={act.busy()}
              disabled={!props.online || act.busy()}
              onPress={() => void act(() => approveStewardProposal(props.envId, props.entry.proposalId))}
            />
          </If>
          <If when={status() !== "snoozed"}>
            <Button
              testID={scopedTestId(scope, `steward-briefing-snooze-${props.entry.proposalId}`)}
              label={t("steward.proposal.snooze24h")}
              disabled={!props.online || act.busy()}
              onPress={() => void act(() => snoozeStewardProposal(props.envId, props.entry.proposalId, Date.now() + SNOOZE_MS))}
            />
          </If>
          <Button
            testID={scopedTestId(scope, `steward-briefing-dismiss-${props.entry.proposalId}`)}
            label={t("steward.proposal.dismiss")}
            disabled={!props.online || act.busy()}
            onPress={() => void act(() => dismissStewardProposal(props.envId, props.entry.proposalId))}
          />
        </If>
      </View>
    </View>
  );
}

export function StewardBriefingCard(props: { itemId: string }) {
  const scope = ThreadScopeContext();
  const thread = () => scope.thread();
  watchStewardProject(() => thread()?.envId, () => thread()?.projectId);
  const value = () => scope.item(props.itemId);
  const briefing = () => value()?.stewardBriefing;
  const error = signal<string | null>(null);

  const activityEntries = () => (briefing()?.entries ?? []).filter((entry) => proposalActionMeta[entry.actionKind].isActivity);
  const repoEntries = () => (briefing()?.entries ?? []).filter((entry) => !proposalActionMeta[entry.actionKind].isActivity);
  const bothGroups = () => activityEntries().length > 0 && repoEntries().length > 0;
  const timeText = () => {
    const at = briefing()?.generatedAt;
    if (at == null) return "";
    return formatStamp(at, prefs().timeFormat);
  };

  return (
    <If when={briefing() ? thread() : undefined}>
      {(currentThread) => {
        const currentBriefing = () => briefing();
        const online = () => isOnline(currentThread().envId);
        return (
          <View testID={scopedTestId(scope, `steward-briefing-${props.itemId}`)} class={`w-full gap-3 px-3.5 py-3 ${panel}`}>
            <View class="flex-row items-center justify-between gap-2">
              <View class="min-w-0 flex-1 flex-row items-center gap-2">
                <Icon name="shield" size={16} tone="2" />
                <Txt weight="semibold" lines={1}>{t("steward.briefing.title")}</Txt>
                <Txt size="small" tone="4" tabular>{timeText()}</Txt>
              </View>
              <View class="shrink-0 rounded-full bg-surface-2 px-2 py-0.5">
                <Txt size="small" tone="2" tabular>
                  {tn("steward.openCount", currentBriefing()?.digest.openCount ?? 0)}
                </Txt>
              </View>
            </View>
            <If when={currentBriefing()?.narrative}>
              {(narrative) => (
                <Txt testID={scopedTestId(scope, `steward-briefing-narrative-${props.itemId}`)} size="small" tone="2">
                  {narrative()}
                </Txt>
              )}
            </If>
            <If when={error()}>
              {(message) => (
                <View class="rounded-(--radius-row) bg-destructive/10 px-2.5 py-1.5">
                  <Txt size="small" tone="destructive">{message()}</Txt>
                </View>
              )}
            </If>
            <If when={(currentBriefing()?.entries.length ?? 0) > 0} else={
              <Txt size="small" tone="3">{t("steward.briefing.allQuiet")}</Txt>
            }>
              <If when={activityEntries().length > 0}>
                <View class="gap-1.5">
                  <If when={bothGroups()}>
                    <Txt size="small" weight="medium" tone="3">{t("steward.briefing.groupActivity")}</Txt>
                  </If>
                  <Each of={activityEntries()} key={(entry) => entry.proposalId}>
                    {(entry) => (
                      <BriefingEntryRow
                        envId={currentThread().envId}
                        projectId={currentThread().projectId}
                        entry={entry()}
                        online={online()}
                        onError={error.set}
                      />
                    )}
                  </Each>
                </View>
              </If>
              <If when={repoEntries().length > 0}>
                <View class="gap-1.5">
                  <If when={bothGroups()}>
                    <Txt size="small" weight="medium" tone="3">{t("steward.briefing.groupRepo")}</Txt>
                  </If>
                  <Each of={repoEntries()} key={(entry) => entry.proposalId}>
                    {(entry) => (
                      <BriefingEntryRow
                        envId={currentThread().envId}
                        projectId={currentThread().projectId}
                        entry={entry()}
                        online={online()}
                        onError={error.set}
                      />
                    )}
                  </Each>
                </View>
              </If>
            </If>
          </View>
        );
      }}
    </If>
  );
}
