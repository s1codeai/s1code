import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatAge, formatClock } from "../../i18n/format";
import { toggled } from "../../lib/collections";
import { latest, task, watch } from "../../lib/reactive";
import { failureText } from "../../shared/failures";
import { agentsIn, isOnline, workspacesIn } from "../../store/session";
import {
  approveStewardProposal,
  askSteward,
  closeStewardDialog,
  configureSteward,
  dismissStewardProposal,
  fetchStewardState,
  onStewardProposal,
  runStewardPatrol,
  saveStewardMemory,
  snoozeStewardProposal,
  stewardDialogTarget,
  stewardOf,
} from "../../store/steward";
import type {
  ProposalActionKindView,
  ProposalView,
  StewardBriefingModeView,
  StewardRecordView,
  StewardStateView,
  StewardStatusView,
} from "../../store/types";
import { Button } from "../../ui/Button";
import { Checkbox } from "../../ui/Checkbox";
import { Dialog, DialogNotice } from "../../ui/Dialog";
import { Glyph } from "../../ui/Glyph";
import { Icon } from "../../ui/Icon";
import { Segmented } from "../../ui/Segmented";
import { Select } from "../../ui/Select";
import { Switch } from "../../ui/Switch";
import { TextField } from "../../ui/TextField";
import { Txt } from "../../ui/Txt";
import { prefs } from "../settings/prefs";
import { StewardRuleSetup } from "./StewardRuleSetup";
import {
  AUTO_APPROVE_KINDS,
  autoApproveLabels,
  BRIEFING_MODES,
  briefingModeLabels,
  IDLE_THRESHOLD_VALUES,
  idleThresholdLabels,
  INTERVAL_VALUES,
  intervalLabels,
  isActionableProposal,
  isActiveProposal,
  jumpToThread,
  proposalActionMeta,
  proposalFormatters,
  proposalStatusMeta,
  proposalTargetThreads,
  stewardStatusMeta,
  triagePriorityMeta,
  type AutoApproveKind,
  type IdleThresholdValue,
  type IntervalValue,
} from "./stewardPresentation";

const SNOOZE_MS = 24 * 60 * 60 * 1000;

function StatusBadge(props: { status: StewardStatusView }) {
  const meta = () => stewardStatusMeta[props.status];
  return (
    <View testID="steward-dialog-status" class="flex-row items-center gap-1.5 rounded-full bg-surface-2 px-2 py-0.5">
      <Glyph kind={meta().glyph} />
      <Txt size="small" tone={meta().tone} weight="medium">
        {meta().label()}
      </Txt>
    </View>
  );
}

function ProposalCard(props: {
  envId: string;
  proposal: ProposalView;
  online: boolean;
  busy: boolean;
  onAction: (run: () => Promise<{ ok: boolean; code?: import("../../store/types").FailureCode | null }>) => void;
}) {
  const info = () => proposalFormatters[props.proposal.payloadKind](props.proposal);
  const actionMeta = () => proposalActionMeta[props.proposal.actionKind];
  const statusInfo = () => proposalStatusMeta[props.proposal.status];
  const targets = () => proposalTargetThreads(props.proposal);
  const targetLabel = (title: string | undefined, count: number) =>
    count > 1 && title ? t("steward.proposal.openNamedThread", { title }) : t("steward.proposal.openThread");
  const extraOverlapCount = () => {
    const total = info().totalOverlapFiles;
    const shown = info().samplePaths.length;
    return total !== undefined && total > shown ? total - shown : 0;
  };

  return (
    <View
      testID={`steward-proposal-${props.proposal.proposalId}`}
      class="gap-2 rounded-(--radius-card) border border-line-1 bg-surface-1 p-3"
    >
      <View class="flex-row items-start justify-between gap-2">
        <View class="min-w-0 flex-1 flex-row items-start gap-2">
          <View class="pt-0.5">
            <Icon name={info().icon} size={16} tone="3" />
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
        <View class="shrink-0 rounded-full bg-surface-2 px-2 py-0.5">
          <Txt size="small" tone={statusInfo().tone}>
            {statusInfo().label()}
          </Txt>
        </View>
      </View>
      <If when={info().samplePaths.length > 0}>
        <View class="flex-row flex-wrap items-center gap-1 pl-6">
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
      <If when={props.proposal.triage}>
        {(triage) => (
          <View testID={`steward-proposal-triage-${props.proposal.proposalId}`} class="gap-1 rounded-(--radius-row) bg-surface-2 px-2.5 py-2">
            <View class="flex-row items-center gap-2">
              <Txt size="small" weight="medium" tone={triagePriorityMeta[triage().priority].tone}>
                {triagePriorityMeta[triage().priority].label()}
              </Txt>
              <If when={triage().duplicateOf}>
                {(duplicate) => (
                  <Txt size="small" tone="3">
                    {t("steward.triage.duplicateOf", { number: duplicate() })}
                  </Txt>
                )}
              </If>
            </View>
            <Txt size="small" tone="2">
              {triage().summary}
            </Txt>
          </View>
        )}
      </If>
      <If when={props.proposal.errorCode}>
        {(errorCode) => (
          <Txt size="small" tone="destructive">
            {t("steward.proposal.error", { code: errorCode() })}
          </Txt>
        )}
      </If>
      <View class="flex-row flex-wrap items-center justify-between gap-2">
        <Txt size="small" tone="4">
          {formatAge(props.proposal.updatedAt, Date.now())}
        </Txt>
        <View class="flex-row flex-wrap items-center gap-1.5">
          <Each of={targets()} key={(target) => target.threadId}>
            {(target) => (
              <Button
                label={targetLabel(target().title, targets().length)}
                icon="chat"
                variant={actionMeta().isActivity ? "solid" : "outline"}
                testID={
                  targets().length === 1
                    ? `steward-proposal-thread-${props.proposal.proposalId}`
                    : `steward-proposal-thread-${props.proposal.proposalId}-${target().threadId}`
                }
                onPress={() => jumpToThread(props.envId, target().threadId)}
              />
            )}
          </Each>
          <If when={isActionableProposal(props.proposal.status)}>
            <If when={props.proposal.status !== "snoozed"}>
              <Button
                label={t("steward.proposal.snooze24h")}
                disabled={!props.online || props.busy}
                testID={`steward-proposal-snooze-${props.proposal.proposalId}`}
                onPress={() => props.onAction(() => snoozeStewardProposal(props.envId, props.proposal.proposalId, Date.now() + SNOOZE_MS))}
              />
            </If>
            <Button
              label={t("steward.proposal.dismiss")}
              disabled={!props.online || props.busy}
              testID={`steward-proposal-dismiss-${props.proposal.proposalId}`}
              onPress={() => props.onAction(() => dismissStewardProposal(props.envId, props.proposal.proposalId))}
            />
            <If when={!actionMeta().isActivity}>
              <Button
                label={actionMeta().primaryAction()}
                variant="solid"
                disabled={!props.online || props.busy}
                testID={`steward-proposal-approve-${props.proposal.proposalId}`}
                onPress={() => props.onAction(() => approveStewardProposal(props.envId, props.proposal.proposalId))}
              />
            </If>
          </If>
        </View>
      </View>
    </View>
  );
}

function ConfigAndMemorySection(props: {
  envId: string;
  projectId: string;
  record: StewardRecordView;
  soulText: string;
  memoryText: string;
  online: boolean;
  busy: boolean;
  onSoulEdit: (value: string) => void;
  onMemoryEdit: (value: string) => void;
  onConfigure: (patch: Parameters<typeof configureSteward>[2]) => Promise<void>;
  onSaveMemory: (target: "soul" | "memory", content: string) => Promise<void>;
}) {
  const memoryTab = signal<"soul" | "memory">("soul");
  const intervalValue = (): IntervalValue => {
    const raw = String(props.record.patrolIntervalMinutes) as IntervalValue;
    return INTERVAL_VALUES.includes(raw) ? raw : "15";
  };
  const idleValue = (): IdleThresholdValue => {
    const raw = String(props.record.idleThresholdMinutes) as IdleThresholdValue;
    return IDLE_THRESHOLD_VALUES.includes(raw) ? raw : "30";
  };
  const agentOptions = () => [
    { value: "", label: t("steward.config.agentDefault") },
    ...agentsIn(props.envId).filter((agent) => agent.enabled).map((agent) => ({ value: agent.agentId, label: agent.name })),
  ];
  const autoApproveSet = () => new Set<ProposalActionKindView>(props.record.autoApprove);
  const toggleAutoApprove = (kind: AutoApproveKind, checked: boolean) => {
    const next = [...toggled(autoApproveSet(), kind, checked)];
    void props.onConfigure({ autoApprove: next });
  };
  return (
    <View testID="steward-config-section" class="gap-3 rounded-(--radius-card) border border-line-1 bg-surface-1 p-3">
      <View class="flex-row items-center justify-between gap-3">
        <Txt weight="medium">{t("steward.config.interval")}</Txt>
        <Select<IntervalValue>
          testID="steward-interval-select"
          label={t("steward.config.interval")}
          value={intervalValue()}
          disabled={!props.online || props.busy}
          options={INTERVAL_VALUES.map((value) => ({ value, label: intervalLabels[value]() }))}
          onChange={(value) => void props.onConfigure({ patrolIntervalMinutes: Number(value) })}
        />
      </View>
      <View class="flex-row items-center justify-between gap-3">
        <Txt weight="medium">{t("steward.config.idleThreshold")}</Txt>
        <Select<IdleThresholdValue>
          testID="steward-idle-select"
          label={t("steward.config.idleThreshold")}
          value={idleValue()}
          disabled={!props.online || props.busy}
          options={IDLE_THRESHOLD_VALUES.map((value) => ({ value, label: idleThresholdLabels[value]() }))}
          onChange={(value) => void props.onConfigure({ idleThresholdMinutes: Number(value) })}
        />
      </View>
      <View class="flex-row items-center justify-between gap-3">
        <Txt weight="medium">{t("steward.config.agent")}</Txt>
        <Select<string>
          testID="steward-agent-select"
          label={t("steward.config.agent")}
          value={props.record.agentId ?? ""}
          disabled={!props.online || props.busy}
          options={agentOptions()}
          onChange={(value) => void props.onConfigure({ agentId: value })}
        />
      </View>
      <View class="flex-row items-center justify-between gap-3">
        <Txt weight="medium">{t("steward.config.briefingMode")}</Txt>
        <Segmented<StewardBriefingModeView>
          testID="steward-briefing-mode"
          label={t("steward.config.briefingMode")}
          value={props.record.briefingMode}
          options={BRIEFING_MODES.map((mode) => ({
            value: mode,
            label: briefingModeLabels[mode](),
            testID: `steward-briefing-mode-${mode}`,
          }))}
          onChange={(mode) => {
            if (!props.online || props.busy) return;
            void props.onConfigure({ briefingMode: mode });
          }}
        />
      </View>
      <View class="flex-row items-center justify-between gap-3">
        <View class="min-w-0 flex-1 gap-0.5">
          <Txt weight="medium">{t("steward.config.triage")}</Txt>
          <Txt size="small" tone="3">{t("steward.config.triageHint")}</Txt>
        </View>
        <Switch
          testID="steward-triage-switch"
          label={t("steward.config.triage")}
          checked={props.record.triageEnabled}
          disabled={!props.online || props.busy}
          onChange={(checked) => void props.onConfigure({ triageEnabled: checked })}
        />
      </View>
      <View class="gap-1.5">
        <Txt weight="medium">{t("steward.config.autoApprove")}</Txt>
        <Txt size="small" tone="3">{t("steward.config.autoApproveHint")}</Txt>
        <Each of={AUTO_APPROVE_KINDS}>
          {(kind) => (
            <View class="flex-row items-center gap-2 py-0.5">
              <Checkbox
                testID={`steward-auto-${kind()}`}
                label={autoApproveLabels[kind()]()}
                checked={autoApproveSet().has(kind())}
                disabled={!props.online || props.busy}
                onChange={(checked) => toggleAutoApprove(kind(), checked)}
              />
              <Txt size="small">{autoApproveLabels[kind()]()}</Txt>
            </View>
          )}
        </Each>
      </View>
      <View class="gap-2 border-t border-line-1 pt-2">
        <Txt size="small" tone="3">{t("steward.memory.note")}</Txt>
        <View class="flex-row items-center justify-between gap-2">
          <Segmented<"soul" | "memory">
            testID="steward-memory-tabs"
            label={t("steward.memory.tabs")}
            value={memoryTab()}
            options={[
              { value: "soul", label: t("steward.memory.soulLabel"), testID: "steward-memory-tab-soul" },
              { value: "memory", label: t("steward.memory.memoryLabel"), testID: "steward-memory-tab-memory" },
            ]}
            onChange={memoryTab.set}
          />
          <Button
            label={t("steward.memory.save")}
            variant="outline"
            disabled={!props.online || props.busy}
            testID={memoryTab() === "soul" ? "steward-soul-save" : "steward-memory-save"}
            onPress={() => void props.onSaveMemory(memoryTab(), memoryTab() === "soul" ? props.soulText : props.memoryText)}
          />
        </View>
        <If
          when={memoryTab() === "soul"}
          else={
            <TextField
              testID="steward-memory-editor"
              label={t("steward.memory.memoryLabel")}
              placeholder={t("steward.memory.memoryPlaceholder")}
              value={props.memoryText}
              multiline
              mono
              width="full"
              disabled={!props.online || props.busy}
              onEdit={props.onMemoryEdit}
            />
          }
        >
          <TextField
            testID="steward-soul-editor"
            label={t("steward.memory.soulLabel")}
            placeholder={t("steward.memory.soulPlaceholder")}
            value={props.soulText}
            multiline
            mono
            width="full"
            disabled={!props.online || props.busy}
            onEdit={props.onSoulEdit}
          />
        </If>
      </View>
    </View>
  );
}

function upsertProposal(list: ProposalView[], next: ProposalView): ProposalView[] {
  const index = list.findIndex((item) => item.proposalId === next.proposalId);
  if (index < 0) return [next, ...list];
  return list.map((item, at) => (at === index ? next : item));
}

function StewardDialogContent(props: { envId: string; projectId: string }) {
  const state = signal<StewardStateView | null>(null);
  const error = signal<string | null>(null);
  const tab = signal<"active" | "history">("active");
  const configOpen = signal(false);
  const soulDraft = signal("");
  const memoryDraft = signal("");
  const nextLoad = latest();

  const applyLoadedState = (loaded: StewardStateView, syncDrafts: boolean) => {
    if (!loaded.ok) {
      error.set(failureText(loaded.code));
      return;
    }
    error.set(null);
    state.set(loaded);
    if (syncDrafts && loaded.memory) {
      soulDraft.set(loaded.memory.soul);
      memoryDraft.set(loaded.memory.memory);
    }
  };

  const reload = async (syncDrafts = false) => {
    const current = nextLoad();
    const loaded = await fetchStewardState(props.envId, props.projectId);
    if (!current()) return;
    applyLoadedState(loaded, syncDrafts);
  };

  watch(() => `${props.envId}/${props.projectId}`, () => {
    state.set(null);
    error.set(null);
    configOpen.set(false);
    void reload(true);
    return onStewardProposal((envId, proposal) => {
      if (envId !== props.envId || proposal.projectId !== props.projectId) return;
      state.update((current) => current ? { ...current, proposals: upsertProposal(current.proposals, proposal) } : current);
    });
  });

  watch(() => {
    const current = stewardOf(props.envId, props.projectId);
    return current ? `${current.enabled}:${current.status}:${current.openProposalCount}:${current.lastPatrolAt ?? 0}` : "";
  }, () => {
    if (state()) void reload(false);
  });

  const projectName = () => workspacesIn(props.envId).find((item) => item.projectId === props.projectId)?.name ?? props.projectId;
  const online = () => isOnline(props.envId);
  const summary = () => stewardOf(props.envId, props.projectId);
  const record = () => state()?.record;
  const status = (): StewardStatusView => summary()?.status ?? record()?.status ?? "disabled";
  const enabled = () => record()?.enabled ?? summary()?.enabled ?? false;
  const allProposals = () => [...(state()?.proposals ?? [])].sort(
    (left, right) => Number(proposalActionMeta[left.actionKind].isActivity) - Number(proposalActionMeta[right.actionKind].isActivity),
  );
  const activeProposals = () => allProposals().filter((item) => isActiveProposal(item.status));
  const historyProposals = () => allProposals().filter((item) => !isActiveProposal(item.status));
  const shownProposals = () => (tab() === "active" ? activeProposals() : historyProposals());

  const act = task(async (run: () => Promise<void>) => {
    error.set(null);
    await run();
  });

  const handleToggleEnabled = (checked: boolean) => act(async () => {
    const updated = await configureSteward(props.envId, props.projectId, { enabled: checked });
    applyLoadedState(updated, true);
  });

  const handlePatrol = (deliverBriefing: boolean) => act(async () => {
    const report = await runStewardPatrol(props.envId, props.projectId, deliverBriefing);
    if (!report.ok) {
      error.set(failureText(report.code));
      return;
    }
    await reload(false);
  });

  const handleAsk = () => act(async () => {
    const asked = await askSteward(props.envId, props.projectId);
    if (!asked.ok) error.set(failureText(asked.code));
  });

  const handleConfigure = (patch: Parameters<typeof configureSteward>[2]) => act(async () => {
    const updated = await configureSteward(props.envId, props.projectId, patch);
    applyLoadedState(updated, false);
  });

  const handleSaveMemory = (target: "soul" | "memory", content: string) => act(async () => {
    const result = await saveStewardMemory(props.envId, props.projectId, target, content);
    if (!result.ok) {
      error.set(failureText(result.code, result.detail));
      return;
    }
    await reload(true);
  });

  const handleProposalAction = (run: () => Promise<{ ok: boolean; code?: import("../../store/types").FailureCode | null }>) => {
    void act(async () => {
      const result = await run();
      if (!result.ok) {
        error.set(failureText(result.code));
        return;
      }
      await reload(false);
    });
  };

  const subtitleText = () => {
    const patrolAt = record()?.lastPatrolAt ?? summary()?.lastPatrolAt;
    const nextReportAt = record()?.nextReportAt ?? summary()?.nextReportAt;
    const patrolText = patrolAt
      ? t("steward.lastPatrol", { age: formatAge(patrolAt, Date.now()) })
      : t("steward.neverPatrolled");
    if (enabled() && nextReportAt != null) {
      const mode = prefs().timeFormat === "12h" ? "12h" : "24h";
      return `${patrolText} · ${t("steward.details.nextReport", { time: formatClock(nextReportAt, mode) })}`;
    }
    return patrolText;
  };

  return (
    <Dialog
      open
      size="wide"
      title={t("steward.dialogTitle", { project: projectName() })}
      dismissLabel={t("common.close")}
      testID="steward-dialog"
      meta={<StatusBadge status={status()} />}
      onOpenChange={(open) => {
        if (!open) closeStewardDialog();
      }}
      actions={
        <View class="flex-row items-center gap-2">
          <Button
            label={t("steward.runPatrol")}
            icon="refresh"
            variant="outline"
            busy={act.busy() || status() === "patrolling"}
            disabled={!online() || act.busy() || status() === "patrolling"}
            testID="steward-run-patrol"
            onPress={() => void handlePatrol(false)}
          />
          <Button
            label={t("steward.sendBriefing")}
            icon="bell"
            variant="outline"
            disabled={!online() || act.busy() || status() === "patrolling"}
            testID="steward-send-briefing"
            onPress={() => void handlePatrol(true)}
          />
          <Button
            label={t("steward.ask")}
            icon="chat"
            variant="solid"
            disabled={!online() || act.busy()}
            testID="steward-ask-button"
            onPress={() => void handleAsk()}
          />
        </View>
      }
    >
      <View class="gap-3 rounded-(--radius-card) bg-surface-1 px-3 py-2.5">
        <View class="flex-row items-center justify-between gap-3">
          <View class="min-w-0 flex-1 gap-0.5">
            <Txt weight="medium">{t("steward.enableLabel")}</Txt>
            <Txt size="small" tone="3">{subtitleText()}</Txt>
          </View>
          <Switch
            testID="steward-enabled-switch"
            label={t("steward.enableLabel")}
            checked={enabled()}
            disabled={!online() || act.busy()}
            onChange={(checked) => void handleToggleEnabled(checked)}
          />
        </View>
        <StewardRuleSetup
          envId={props.envId}
          projectId={props.projectId}
          initialInstruction={record()?.instruction}
          online={online()}
          busy={act.busy()}
          presetBehavior="preview"
          applyLabel={t("steward.setup.applyEnable")}
          testIDPrefix="steward-dialog"
          onApplied={(updated) => applyLoadedState(updated, true)}
          onError={error.set}
        />
      </View>
      <If when={status() === "mcpUnsupported"}>
        <DialogNotice tone="neutral" testID="steward-mcp-unsupported">
          <Txt size="small" tone="2">
            {t("steward.mcpUnsupportedNote")}
          </Txt>
        </DialogNotice>
      </If>
      <If when={error()}>
        {(message) => (
          <DialogNotice tone="error" testID="steward-dialog-error">
            <Txt size="small" tone="destructive">
              {message()}
            </Txt>
          </DialogNotice>
        )}
      </If>
      <View class="flex-row items-center justify-between gap-2">
        <Segmented<"active" | "history">
          testID="steward-proposals-tabs"
          label={t("steward.proposals.filter")}
          value={tab()}
          options={[
            {
              value: "active",
              label: t("steward.proposals.activeTab", { count: activeProposals().length }),
              testID: "steward-tab-active",
            },
            {
              value: "history",
              label: t("steward.proposals.historyTab", { count: historyProposals().length }),
              testID: "steward-tab-history",
            },
          ]}
          onChange={tab.set}
        />
        <Button
          label={t("steward.config.toggle")}
          icon={configOpen() ? "chevron-down" : "chevron-right"}
          testID="steward-config-toggle"
          onPress={() => configOpen.set(!configOpen())}
        />
      </View>
      <If
        when={shownProposals().length > 0}
        else={
          <View testID="steward-proposals-empty" class="items-center rounded-(--radius-card) bg-surface-1 px-4 py-6">
            <Txt tone="3" size="small">
              {tab() === "active" ? t("steward.proposals.emptyActive") : t("steward.proposals.emptyHistory")}
            </Txt>
          </View>
        }
      >
        <View class="gap-2">
          <Each of={shownProposals()} key={(item) => item.proposalId}>
            {(item) => (
              <ProposalCard
                envId={props.envId}
                proposal={item()}
                online={online()}
                busy={act.busy()}
                onAction={handleProposalAction}
              />
            )}
          </Each>
        </View>
      </If>
      <If when={configOpen() ? record() : undefined}>
        {(liveRecord) => (
          <ConfigAndMemorySection
            envId={props.envId}
            projectId={props.projectId}
            record={liveRecord()}
            soulText={soulDraft()}
            memoryText={memoryDraft()}
            online={online()}
            busy={act.busy()}
            onSoulEdit={soulDraft.set}
            onMemoryEdit={memoryDraft.set}
            onConfigure={handleConfigure}
            onSaveMemory={handleSaveMemory}
          />
        )}
      </If>
    </Dialog>
  );
}

export function StewardDialogHost() {
  return (
    <If when={stewardDialogTarget()}>
      {(target) => <StewardDialogContent envId={target().envId} projectId={target().projectId} />}
    </If>
  );
}
