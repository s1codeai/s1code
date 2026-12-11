import { computed, openUrl, Scroll, signal, View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { layoutNext } from "../../ui/motion";
import { watch } from "../../lib/reactive";
import { joinParts, tn } from "../../i18n/format";
import { checkUpdates, startUpdates, updateBusy, updates } from "../../store/updates";
import { reportAsync } from "../../shared/feedback";
import type { UpdateMachineView, UpdateSelection } from "../../store/types";
import { isNarrow } from "../../ui/layout";
import { Button } from "../../ui/Button";
import { Dialog, DialogNotice } from "../../ui/Dialog";
import { Markdown } from "../../ui/Markdown";
import { busyStatus, errorStatus, StatusLine, type Status } from "../../ui/Status";
import { Txt } from "../../ui/Txt";
import { dismissUpdateNotice, updateNoticeShown } from "./notice";
import { skipText, updateFailure, updateMachineName } from "./presentation";

type Request = { selection: UpdateSelection; envId?: string; agentId?: string };

const request = signal<Request | null>(null);

export function openUpdates(selection: UpdateSelection = "everything", envId?: string, agentId?: string, refreshAgents = false) {
  checkUpdates(refreshAgents);
  request.set({ selection, envId, agentId });
}

const titles: Record<UpdateSelection, () => string> = {
  everything: () => t("updates.everything"),
  agents: () => t("updates.updateAgents"),
  daemons: () => t("updates.updateDaemons"),
  machine: () => t("updates.updateDaemon"),
  agent: () => t("updates.updateAgent"),
};

const planColumns = {
  machine: { label: () => t("updates.machine"), width: "min-w-0 flex-1" },
  version: { label: () => t("settings.about.product"), width: "w-[126px] shrink-0" },
  agents: { label: () => t("updates.agents"), width: "min-w-0 flex-1" },
  running: { label: () => t("updates.running"), width: "w-16 shrink-0" },
};

function scope(machine: UpdateMachineView, selected: Request) {
  const withDaemon = selected.selection !== "agents" && selected.selection !== "agent";
  const withAgents = selected.selection !== "daemons" && selected.selection !== "machine";
  return {
    ...machine,
    action: withDaemon ? machine.action : undefined,
    skip: withDaemon ? machine.skip : undefined,
    agents: withAgents ? machine.agents.filter((agent) => agent.latest && (!selected.agentId || selected.agentId === agent.agentId)) : [],
  };
}

function PlanCell(props: { column: Exclude<keyof typeof planColumns, "machine">; testID?: string; children: JSX.Element }) {
  const column = planColumns[props.column];
  return (
    <View testID={props.testID} class={isNarrow() ? "min-w-0 flex-row items-start gap-2" : column.width}>
      <If when={isNarrow()}>
        <View class="w-20 shrink-0"><Txt size="small" tone="3">{column.label()}</Txt></View>
      </If>
      <View class="min-w-0 flex-1">{props.children}</View>
    </View>
  );
}

function PlanRow(props: { row: UpdateMachineView }) {
  const label = () => props.row.action === "restartBundled"
    ? t("updates.thisApp") : updateMachineName(props.row.envId, props.row.label);
  const version = () => props.row.action && props.row.target ? t("updates.versions", {
    current: props.row.current ?? "—", target: props.row.target,
  }) : "—";
  const agents = () => joinParts(props.row.agents.filter((agent) => agent.oneClick).map((agent) => agent.name)) || "—";
  return (
    <View class="min-w-0 gap-1 py-1.5" classList={{ "flex-row items-start gap-2": !isNarrow(), "border-t border-line-1": isNarrow() }} testID={`update-plan-${props.row.envId}`}>
      <View classList={{ "min-w-0 flex-1": !isNarrow() }}><Txt weight="medium" shrink>{label()}</Txt></View>
      <PlanCell column="version"><Txt size="small" tone="2">{version()}</Txt></PlanCell>
      <PlanCell column="agents"><Txt size="small" tone="2" shrink>{agents()}</Txt></PlanCell>
      <PlanCell column="running" testID={`update-plan-running-${props.row.envId}`}>
        <Txt size="small" tone={props.row.action && props.row.running > 0 ? "warning" : "3"} tabular>
          {props.row.action ? props.row.running : "—"}
        </Txt>
      </PlanCell>
    </View>
  );
}

export function UpdatePlan(props: { rows: UpdateMachineView[] }) {
  return (
    <View class="gap-1">
      <If when={!isNarrow()}>
        <View class="flex-row items-center gap-2" testID="update-plan-header">
          <Each of={Object.values(planColumns)}>
            {(column) => <View class={column().width}><Txt size="small" tone="3">{column().label()}</Txt></View>}
          </Each>
        </View>
      </If>
      <Each of={props.rows} key={(row) => row.envId}>{(row) => <PlanRow row={row()} />}</Each>
    </View>
  );
}

export function UpdateDialogHost() {
  const expanded = signal(false);
  const notesExpanded = signal(false);
  const readyToCheck = computed(() => request() !== null && updates().connected);
  watch(readyToCheck, (ready) => {
    if (ready) checkUpdates(false);
  });
  let cancel: ViewRef | undefined;
  const selected = computed(() => {
    const spec = request();
    if (!spec) return [];
    return updates().machines.filter((machine) => !spec.envId || spec.envId === machine.envId).map((machine) => scope(machine, spec));
  });
  const rows = computed(() => selected().filter((machine) => machine.action || machine.agents.some((agent) => agent.oneClick)));
  const skipped = computed(() => selected().filter((machine) => machine.skip || machine.agents.some((agent) => !agent.oneClick)));
  const interrupted = computed(() => rows().reduce((count, row) => count + (row.action ? row.running : 0), 0));
  const appTarget = () => request()?.selection === "everything" ? updates().appTarget : undefined;
  const appInstallable = () => Boolean(appTarget() && updates().appCanInstall);
  const appManualUrl = () => (appTarget() && !updates().appCanInstall ? updates().appUrl : undefined);
  const canRun = () => !updateBusy() && (rows().length > 0 || appInstallable());
  const checkStatus = (): Status | null => {
    const view = updates();
    if (view.loadingRelease || view.loadingApp) return busyStatus(t("updates.checking"), { testID: "updates-checking" });
    const failures = [
      view.releaseFailure && t("updates.checkFailed", { reason: updateFailure(view.releaseFailure) }),
      view.appFailure && t("updates.appCheckFailed", { reason: updateFailure(view.appFailure) }),
    ].filter((text): text is string => Boolean(text));
    if (failures.length > 0) return errorStatus(failures.join(" "), { testID: "updates-check-failed" });
    if (rows().length === 0 && !appTarget()) return { tone: "neutral", text: t("updates.current"), testID: "updates-current" };
    return null;
  };
  const close = () => {
    request.set(null);
    expanded.set(false);
    notesExpanded.set(false);
  };
  const submit = () => {
    const spec = request();
    if (!spec || !canRun()) return;
    reportAsync(startUpdates(spec.selection, spec.envId, spec.agentId));
    close();
  };
  return (
    <Dialog
      open={request() !== null}
      title={titles[request()?.selection ?? "everything"]()}
      size="wide"
      testID="updates-dialog"
      dismissLabel={t("common.cancel")}
      dismissTestID="updates-cancel"
      dismissRef={(button) => { cancel = button; }}
      onOpen={() => cancel?.focus()}
      onOpenChange={(open) => { if (!open) close(); }}
      onSubmit={submit}
      status={request()?.selection === "everything" && updateNoticeShown() ? (
        <Button testID="updates-dismiss-notice" label={t("updates.dismissNotice")} onPress={() => {
          dismissUpdateNotice();
          close();
        }} />
      ) : undefined}
      actions={
        <View class="flex-row items-center gap-2">
          <If when={appManualUrl()}>
            {(url) => (
              <Button
                testID="updates-download-manual"
                variant="outline"
                icon="arrow-down"
                label={t("updates.openDownload")}
                onPress={() => void openUrl(url())}
              />
            )}
          </If>
          <Button testID="updates-confirm" variant="solid" label={t("updates.confirm")} disabled={!canRun()} onPress={submit} />
        </View>
      }
    >
      <StatusLine status={checkStatus()} />
      <If when={appTarget()}>
        {(version) => (
          <View class="gap-1.5" testID="updates-app-plan">
            <Txt size="small" weight="medium">
              {updates().appCanInstall
                ? t("updates.appPlan", { version: version() })
                : t("updates.appManual", { version: version() })}
            </Txt>
            <If when={updates().appNotes}>
              {(notes) => (
                <View class="items-start gap-1">
                  <Button
                    testID="updates-release-notes-toggle"
                    icon="chevron-right"
                    turned={notesExpanded()}
                    label={t("updates.releaseNotes")}
                    onPress={() => { layoutNext(); notesExpanded.set(!notesExpanded()); }}
                  />
                  <If when={notesExpanded()}>
                    <Scroll class="max-h-[180px] w-full rounded-(--radius-box) border border-line-1 bg-surface-1" contentClass="p-2.5" testID="updates-release-notes">
                      <Markdown text={notes()} size="small" />
                    </Scroll>
                  </If>
                </View>
              )}
            </If>
          </View>
        )}
      </If>
      <If when={rows().length > 0}>
        <UpdatePlan rows={rows()} />
      </If>
      <If when={skipped().length > 0}>
        <View class="items-start gap-1">
          <Button testID="updates-skipped" icon="chevron-right" turned={expanded()} label={t("updates.skipped", { count: skipped().length })} onPress={() => { layoutNext(); expanded.set(!expanded()); }} />
          <If when={expanded()}>
            <Each of={skipped()} key={(row) => row.envId}>{(row) => (
              <View class="gap-1 pl-2.5">
                <Txt size="small" weight="medium">{updateMachineName(row().envId, row().label)}</Txt>
                <If when={row().skip}><Txt size="small" tone="3">{skipText(row())}</Txt></If>
                <Each of={row().agents.filter((agent) => !agent.oneClick)} key={(agent) => agent.agentId}>{(agent) => (
                  <Txt size="small" tone="3">{t("updates.agentSkipped", { agent: agent().name })}</Txt>
                )}</Each>
              </View>
            )}</Each>
          </If>
        </View>
      </If>
      <If when={interrupted() > 0}>
        <DialogNotice tone="neutral" testID="updates-interruption">
          <Txt size="small" tone="warning">{tn("updates.interrupted", interrupted())}</Txt>
        </DialogNotice>
      </If>
    </Dialog>
  );
}
