import { computed, Scroll, signal, View, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { requestUpdates } from "./actions";
import { LOCAL } from "../../store/session";
import { checkUpdates, updateBusy, updates } from "../../store/updates";
import { Button } from "../../ui/Button";
import { Chip } from "../../ui/Chip";
import { hoverWidth } from "../../ui/layout";
import { errorStatus, StatusLine } from "../../ui/Status";
import { Txt } from "../../ui/Txt";
import { ManualAppUpdate, UpdatePlan } from "./dialog";
import { dismissUpdateNotice, updateNoticeShown, versionMismatch } from "./notice";
import { checkFailures, skipText, updateMachineName } from "./presentation";
import { checkingUpdates, noticeTargets } from "./progress";
import { whatsNew } from "./results";
import { UpdateHeading, UpdateHighlights } from "./UpdatePreview";
import { scrollbarTheme } from "../../ui/scrollbar";

export function UpdateNotice(props: { close: () => void; first: (button: ViewRef) => void; height?: number }) {
  const failures = computed(() => checkFailures(updates()).join(" "));
  const canRun = () => !checkingUpdates() && !updateBusy() && updates().hasUpdates;
  const submit = () => {
    if (!canRun()) return;
    void requestUpdates();
    props.close();
  };
  const targets = () => noticeTargets().length > 0;
  const expanded = signal(false);
  const notes = () => updates().appNotes?.trim() || undefined;
  const showNotes = (text: string) => {
    whatsNew.set({ version: updates().appTarget ?? undefined, notes: text });
    props.close();
  };
  const skipped = computed(() => updates().machines.filter((row) =>
    (row.skip && !(row.envId === LOCAL && updates().appCanInstall)) || row.agents.some((agent) => agent.latest && !agent.oneClick)));
  return (
    <View class="gap-3 p-3.5" style={{ width: hoverWidth(320), maxHeight: props.height }} testID="updates-notice-popover">
      <If when={checkingUpdates()} else={<UpdateHeading />}>
        <Txt weight="semibold">{t("updates.checking")}</Txt>
      </If>
      <Scroll scrollbar={scrollbarTheme} smoothWheel class="min-h-0 max-h-[352px] shrink" contentClass="gap-2.5">
        <If when={!checkingUpdates()}>
          <StatusLine status={errorStatus(failures(), { testID: "updates-check-failed" })} multiline />
          <If when={!failures() && !targets() && !updates().appTarget}>
            <Txt size="small" tone="3" testID="updates-current">{t("updates.current")}</Txt>
          </If>
        </If>
        <UpdateHighlights />
        <UpdatePlan rows={updates().machines} />
        <ManualAppUpdate view={updates()} />
        <If when={versionMismatch()}>
          {(machine) => (
            <Txt testID="updates-version-skew" size="small" tone="warning">{t("updates.versionSkew", {
              machine: updateMachineName(machine().envId, machine().label),
              server: machine().current ?? "—", client: updates().appVersion,
            })}</Txt>
          )}
        </If>
        <If when={skipped().length > 0}>
          <View class="items-start gap-1">
            <Button testID="updates-skipped" icon="chevron-right" turned={expanded()} label={t("updates.skipped", { count: skipped().length })} onPress={() => expanded.set(!expanded())} />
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
      </Scroll>
      <If when={updates().interrupted > 0}>
        <Txt testID="updates-interruption" size="small" tone="warning">{tn("updates.interrupted", updates().interrupted)}</Txt>
      </If>
      <View class="flex-row flex-wrap items-center justify-end gap-1.5" classList={{ "border-t border-line-1 pt-3": targets() || !!failures() }}>
        <If when={notes()}>
          {(text) => (
            <View class="grow flex-row">
              <Chip testID="updates-notice-notes" label={t("updates.whatsNew")} accessibilityLabel={t("updates.whatsNew")} onPress={() => showNotes(text())} />
            </View>
          )}
        </If>
        <If when={!checkingUpdates() && failures()}>
          <Button testID="updates-recheck" icon="refresh" label={t("updates.retry")} onPress={() => checkUpdates()} />
        </If>
        <If when={updateNoticeShown()}>
          <Button testID="updates-dismiss-notice" label={t("updates.dismissNotice")} onPress={() => {
            dismissUpdateNotice();
            props.close();
          }} />
        </If>
        <If when={targets()}>
          <Button testID="updates-notice-start" buttonRef={props.first} variant="update" round icon="arrow-down" label={t("updates.updateAll")}
            disabled={!canRun()} busy={requestUpdates.busy()} onPress={submit} />
        </If>
      </View>
    </View>
  );
}
