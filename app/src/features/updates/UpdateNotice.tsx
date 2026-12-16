import { computed, Scroll, View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { task } from "../../lib/reactive";
import { LOCAL } from "../../store/session";
import { checkUpdates, updateBusy, updates } from "../../store/updates";
import { Button } from "../../ui/Button";
import { hoverWidth } from "../../ui/layout";
import { errorStatus, StatusLine } from "../../ui/Status";
import { Txt } from "../../ui/Txt";
import { AppUpdateDetails, ReleaseNotes, submitUpdates } from "./dialog";
import { dismissUpdateNotice, machineNotice, updateNoticeShown } from "./notice";
import { appUpdateLabel, appVersions, checkFailures, machineActionLabel, skipText, updateMachineName, updateTargetName } from "./presentation";
import { checkingUpdates, noticeTargets } from "./progress";

export function noticeLabel() {
  if (checkingUpdates()) return t("updates.checking");
  const view = updates();
  const targets = noticeTargets();
  if (!targets.length) return t("updates.check");
  if (!view.hasUpdates && !view.appTarget) return t("updates.view");
  if (targets.length === 1) {
    if (view.hasAgents) return t("updates.updateAgents");
    if (view.appTarget) return t("updates.noticeVersion", { item: appUpdateLabel(view), version: view.appTarget });
    return machineActionLabel(view.machines);
  }
  return t("updates.everything");
}

function VersionRow(props: { name: string; versions: string; detail?: string }) {
  return (
    <View class="min-w-0">
      <View class="min-w-0 flex-row flex-wrap justify-between gap-x-2">
        <Txt size="small" weight="medium" shrink>{props.name}</Txt>
        <Txt size="small" tone="3" tabular shrink>{props.versions}</Txt>
      </View>
      <If when={props.detail}>{(detail) => <Txt size="small" tone="warning">{detail()}</Txt>}</If>
    </View>
  );
}

export function UpdateNotice(props: { close: () => void; height?: number }) {
  const failures = computed(() => checkFailures(updates()).join(" "));
  const canRun = () => !checkingUpdates() && !updateBusy() && updates().hasUpdates;
  const submit = task(async () => {
    if (canRun() && await submitUpdates(updates(), { selection: "everything" })) props.close();
  });
  const targets = () => noticeTargets().length > 0;
  return (
    <View class="gap-2 p-3" style={{ width: hoverWidth(290), maxHeight: props.height }} testID="updates-notice-popover">
      <Txt weight="semibold">{noticeLabel()}</Txt>
      <Scroll smoothWheel class="max-h-[320px] shrink" contentClass="gap-1">
        <If when={!checkingUpdates()}>
          <StatusLine status={errorStatus(failures(), { testID: "updates-check-failed" })} multiline />
          <If when={!failures() && !targets() && !updates().appTarget}>
            <Txt size="small" tone="3" testID="updates-current">{t("updates.current")}</Txt>
          </If>
        </If>
        <If when={updates().appTarget}>
          <VersionRow name={t("settings.about.product")} versions={appVersions(updates())} />
          <AppUpdateDetails view={updates()} />
        </If>
        <Each of={updates().machines} key={(machine) => machine.envId}>{(machine) => (
          <>
            <If when={machineNotice(machine())}>
              <VersionRow name={updateTargetName(machine())}
                versions={t("updates.versions", { current: machine().current ?? "—", target: machine().target ?? "—" })}
                detail={machine().skip ? skipText(machine()) : undefined} />
            </If>
            <Each of={machine().agents.filter((agent) => agent.oneClick)} key={(agent) => agent.agentId}>{(agent) => (
              <VersionRow name={machine().envId === LOCAL ? agent().name : t("updates.agentMachine", {
                name: agent().name, machine: updateMachineName(machine().envId, machine().label),
              })} versions={t("updates.versions", { current: agent().current ?? "—", target: agent().latest ?? "—" })} />
            )}</Each>
          </>
        )}</Each>
        <If when={updates().appNotes}>{(notes) => <ReleaseNotes notes={notes()} />}</If>
      </Scroll>
      <If when={updates().interrupted > 0}>
        <Txt testID="updates-interruption" size="small" tone="warning">{tn("updates.interrupted", updates().interrupted)}</Txt>
      </If>
      <View class="flex-row flex-wrap justify-end gap-1.5">
        <If when={!checkingUpdates() && failures()}>
          <Button testID="updates-recheck" icon="refresh" label={t("updates.retry")} onPress={() => checkUpdates("everything", true)} />
        </If>
        <If when={updateNoticeShown()}>
          <Button testID="updates-dismiss-notice" label={t("updates.dismissNotice")} onPress={() => {
            dismissUpdateNotice();
            props.close();
          }} />
        </If>
        <If when={targets()}>
          <Button testID="updates-notice-start" variant="outline" icon="arrow-down" label={t("updates.updateAll")}
            disabled={!canRun()} busy={submit.busy()} onPress={submit} />
        </If>
      </View>
    </View>
  );
}
