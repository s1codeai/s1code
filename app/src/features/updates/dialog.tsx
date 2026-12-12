import { computed, openUrl, Scroll, signal, View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { layoutNext, Swap } from "../../ui/motion";
import { task, watch } from "../../lib/reactive";
import { tn } from "../../i18n/format";
import { checkUpdates, startUpdates, updateBusy, updatePlan, updates } from "../../store/updates";
import { report } from "../../shared/feedback";
import type { UpdateMachineView, UpdateSelection } from "../../store/types";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { Button } from "../../ui/Button";
import { Dialog, DialogNotice } from "../../ui/Dialog";
import { Markdown } from "../../ui/Markdown";
import { busyStatus, errorStatus, StatusLine, type Status } from "../../ui/Status";
import { Txt } from "../../ui/Txt";
import { dismissUpdateNotice, updateNoticeShown, versionMismatch } from "./notice";
import { appUpdateLabel, appVersions, skipText, updateFailure, updateMachineName } from "./presentation";

type Request = { selection: UpdateSelection; envId?: string; agentId?: string };

const request = signal<Request | null>(null);

export function openUpdates(selection: UpdateSelection = "everything", envId?: string, agentId?: string) {
  if (updateBusy()) return;
  checkUpdates(selection, selection === "everything");
  request.set({ selection, envId, agentId });
}

const titles: Record<UpdateSelection, () => string> = {
  everything: () => t("updates.everything"),
  app: () => t("updates.updateApp"),
  failed: () => t("updates.retryFailed"),
  agents: () => t("updates.updateAgents"),
  daemons: () => t("updates.updateDaemons"),
  machine: () => t("updates.updateDaemon"),
  agent: () => t("updates.updateAgent"),
};

function PlanGroup(props: { icon: IconName; title: string; testID: string; children: JSX.Element }) {
  return (
    <View testID={props.testID} class="gap-1.5">
      <View class="flex-row items-center gap-1.5">
        <Icon name={props.icon} size={14} tone="3" />
        <Txt size="small" weight="medium" tone="2">{props.title}</Txt>
      </View>
      <View class="overflow-hidden rounded-(--radius-box) bg-surface-1 px-3">
        <View class="-mt-px">{props.children}</View>
      </View>
    </View>
  );
}

function PlanRow(props: { name: string; machine?: string; versions: string; testID?: string; children?: JSX.Element }) {
  return (
    <View testID={props.testID} class="min-w-0 gap-1 border-t border-line-1 py-2.5">
      <View class="min-w-0 flex-row flex-wrap items-center justify-between gap-x-3 gap-y-1">
        <View class="min-w-[120px] flex-1 gap-0.5">
          <Txt weight="medium" shrink>{props.name}</Txt>
          <If when={props.machine}>{(name) => <Txt size="small" tone="3" shrink>{name()}</Txt>}</If>
        </View>
        <Txt size="code" tone="2" tabular shrink>{props.versions}</Txt>
      </View>
      {props.children}
    </View>
  );
}

export function UpdatePlan(props: { rows: UpdateMachineView[] }) {
  const daemons = () => props.rows.filter((row) => row.action);
  const providers = () => props.rows.filter((row) => row.agents.some((agent) => agent.oneClick));
  return (
    <>
      <If when={daemons().length > 0}>
        <PlanGroup icon="laptop" title={t("updates.system")} testID="update-plan-system">
          <Each of={daemons()} key={(row) => row.envId}>{(row) => (
            <PlanRow testID={`update-plan-${row().envId}`} name={updateMachineName(row().envId, row().label)}
              versions={t("updates.versions", { current: row().current ?? "—", target: row().target ?? "—" })}>
              <If when={row().action === "restartBundled"}>
                <Txt size="small" tone="3">{t("updates.restartBundled", { target: row().target ?? "—" })}</Txt>
              </If>
              <If when={row().running > 0}>
                <Txt testID={`update-plan-running-${row().envId}`} size="small" tone="warning">{tn("updates.running", row().running)}</Txt>
              </If>
            </PlanRow>
          )}</Each>
        </PlanGroup>
      </If>
      <If when={providers().length > 0}>
        <PlanGroup icon="agent" title={t("updates.providers")} testID="update-plan-providers">
          <Each of={providers()} key={(row) => row.envId}>{(row) => (
            <View testID={row().action ? undefined : `update-plan-${row().envId}`}>
              <Each of={row().agents.filter((agent) => agent.oneClick)} key={(agent) => agent.agentId}>{(agent) => (
                <PlanRow name={agent().name} machine={updateMachineName(row().envId, row().label)}
                  versions={t("updates.versions", { current: agent().current ?? "—", target: agent().latest ?? "—" })} />
              )}</Each>
            </View>
          )}</Each>
        </PlanGroup>
      </If>
    </>
  );
}

export function UpdateDialogHost() {
  const expanded = signal(false);
  const notesExpanded = signal(false);
  const connected = computed(() => updates().connected);
  watch(connected, (online) => {
    if (online) checkUpdates("daemons", false);
  });
  let cancel: ViewRef | undefined;
  const plan = computed(() => {
    const spec = request();
    return spec ? updatePlan(spec.selection, spec.envId, spec.agentId) : updates();
  });
  const rows = () => plan().machines;
  const skipped = computed(() => rows().filter((machine) => machine.skip || machine.agents.some((agent) => agent.latest && !agent.oneClick)));
  const checking = () => plan().loadingRelease || plan().loadingApp || plan().loadingAgents;
  const canRun = () => !updateBusy() && !checking() && plan().hasUpdates;
  const failures = computed(() => {
    const view = plan();
    return [
      view.appFailure && t("updates.appCheckFailed", { reason: updateFailure(view.appFailure) }),
      view.releaseFailure && t("updates.checkFailed", { reason: updateFailure(view.releaseFailure) }),
      view.agentFailure && t("updates.providerCheckFailed", { reason: updateFailure(view.agentFailure) }),
    ].filter((text): text is string => Boolean(text));
  });
  const checkStatus = (): Status | null => {
    if (checking()) return busyStatus(t("updates.checking"), { testID: "updates-checking" });
    if (failures().length) return errorStatus(failures().join(" "), { testID: "updates-check-failed" });
    if (!plan().hasUpdates && !plan().appTarget) return { tone: "neutral", text: t("updates.current"), testID: "updates-current" };
    return null;
  };
  const close = () => {
    request.set(null);
    expanded.set(false);
    notesExpanded.set(false);
  };
  const submit = task(async () => {
    const spec = request();
    if (!spec || !canRun()) return;
    const result = await startUpdates(spec.selection, spec.envId ?? null, spec.agentId ?? null, plan().updateKeys, plan().interrupted);
    if (result.ok) close();
    else report(result);
  });
  const confirmLabel = () => {
    if (request()?.selection === "everything" && plan().updateKeys.length > 1) return t("updates.updateAll");
    return t("updates.confirm");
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
      busy={submit.busy()}
      status={request()?.selection === "everything" && updateNoticeShown() && !checking() ? (
        <Button testID="updates-dismiss-notice" label={t("updates.dismissNotice")} onPress={() => {
          dismissUpdateNotice();
          close();
        }} />
      ) : undefined}
      actions={
        <View class="flex-row items-center gap-2">
          <If when={!checking() && failures().length > 0}>
            <Button testID="updates-recheck" variant="outline" icon="refresh" label={t("updates.retry")}
              onPress={() => checkUpdates(request()?.selection ?? "everything", true)} />
          </If>
          <Button testID="updates-confirm" variant="solid" icon="arrow-down" busy={checking() || submit.busy()}
            label={confirmLabel()} disabled={!canRun()} onPress={submit} />
        </View>
      }
    >
      <If when={checkStatus()}>
        <Swap value={checkStatus()?.tone} kind="fade"><StatusLine status={checkStatus()} multiline /></Swap>
      </If>
      <If when={plan().appTarget}>
        {(version) => (
          <PlanGroup icon="arrow-down" title={appUpdateLabel(plan())} testID="updates-app-plan">
            <PlanRow name={t("settings.about.product")} versions={appVersions(plan())}>
              <Txt size="small" tone="3">
                {plan().appCanInstall ? t("updates.appPlan") : t("updates.appManual", { version: version() })}
              </Txt>
              <If when={plan().appCanInstall ? undefined : plan().appUrl}>
                {(url) => <View class="items-start"><Button testID="updates-download-manual" variant="outline"
                  icon="external" label={t("updates.openDownload")} onPress={() => void openUrl(url())} /></View>}
              </If>
              <If when={plan().appNotes}>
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
            </PlanRow>
          </PlanGroup>
        )}
      </If>
      <UpdatePlan rows={rows()} />
      <If when={request()?.selection === "everything" ? versionMismatch() : undefined}>
        {(machine) => (
          <Txt testID="updates-version-skew" size="small" tone="warning">{t("updates.versionSkew", {
            machine: updateMachineName(machine().envId, machine().label),
            server: machine().current ?? "—", client: updates().appVersion,
          })}</Txt>
        )}
      </If>
      <If when={skipped().length > 0}>
        <View class="items-start gap-1">
          <Button testID="updates-skipped" icon="chevron-right" turned={expanded()} label={t("updates.skipped", { count: skipped().length })} onPress={() => { layoutNext(); expanded.set(!expanded()); }} />
          <If when={expanded()}>
            <Each of={skipped()} key={(row) => row.envId}>{(row) => (
              <View class="gap-1 pl-2.5">
                <Txt size="small" weight="medium">{updateMachineName(row().envId, row().label)}</Txt>
                <If when={row().skip}><Txt size="small" tone="3">{skipText(row())}</Txt></If>
                <Each of={row().agents.filter((agent) => agent.latest && !agent.oneClick)} key={(agent) => agent.agentId}>{(agent) => (
                  <Txt size="small" tone="3">{t("updates.agentSkipped", { agent: agent().name })}</Txt>
                )}</Each>
              </View>
            )}</Each>
          </If>
        </View>
      </If>
      <If when={plan().interrupted > 0}>
        <DialogNotice tone="neutral" testID="updates-interruption">
          <Txt size="small" tone="warning">{tn("updates.interrupted", plan().interrupted)}</Txt>
        </DialogNotice>
      </If>
    </Dialog>
  );
}
