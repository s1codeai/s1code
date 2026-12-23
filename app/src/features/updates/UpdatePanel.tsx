import { computed, inputModality, Scroll, View, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { displayAppVersion, dismissUpdates, updates } from "../../store/updates";
import { Button } from "../../ui/Button";
import { MicroButton } from "../../ui/IconButton";
import { isNarrow } from "../../ui/layout";
import { scrollbarTheme } from "../../ui/scrollbar";
import { StatusLine, warningStatus, type Status } from "../../ui/Status";
import { Txt } from "../../ui/Txt";
import { updateAction } from "./actions";
import { dismissUpdateNotice, updateNoticeShown } from "./notice";
import { runClock, updateRows, updateStatus, updateSummary, visibleUpdateRun } from "./progress";
import { whatsNew } from "./results";

export function UpdateMachines(props: { testID: string }) {
  return (
    <View class="gap-1.5" testID={props.testID} accessibilityLabel={t("updates.machines")}>
      <Each of={updateRows()} key={(row) => row.id}>{(row) => (
        <View class="min-w-0 flex-row items-center justify-between gap-3" testID={`update-machine-${row().id}`}>
          <Txt size="small" tone="2" shrink lines={1}>{row().name}</Txt>
          <Txt size="small" tone={row().failed ? "destructive" : "3"} shrink lines={1} tabular>{row().state}</Txt>
        </View>
      )}</Each>
    </View>
  );
}

type UpdateButtonProps = { testID: string; first?: (button: ViewRef) => void; close?: () => void };

export function UpdateButton(props: UpdateButtonProps) {
  const action = computed(updateAction);
  const press = () => {
    if (visibleUpdateRun()?.phase === "ready" || inputModality() === "keyboard") props.close?.();
    action().press?.();
  };
  return (
    <Button testID={props.testID} buttonRef={(button) => props.first?.(button)} variant={action().main && !action().busy ? "update" : "outline"}
      icon={action().icon} label={action().label} steady busy={action().busy} disabled={!action().press} onPress={press} />
  );
}

export function UpdateActions(props: UpdateButtonProps) {
  const notes = () => updates().appTarget ? updates().appNotes?.trim() || undefined : undefined;
  return (
    <>
      <If when={notes()}>
        {(text) => (
          <Button testID="updates-notes" variant="outline" label={t("updates.whatsNew")} onPress={() => {
            whatsNew.set({ version: updates().appTarget ?? undefined, notes: text() });
            props.close?.();
          }} />
        )}
      </If>
      <UpdateButton testID={props.testID} first={(button) => props.first?.(button)} close={() => props.close?.()} />
    </>
  );
}

export function UpdatePanel(props: { close: () => void; first?: (button: ViewRef) => void }) {
  const now = runClock();
  const status = (): Status | null => {
    const current = updateStatus(now());
    if (current) return current;
    return updates().interrupted > 0
      ? warningStatus(tn("updates.interrupted", updates().interrupted), { testID: "updates-interruption" })
      : null;
  };
  const hint = () => updates().appTarget
    ? t("updates.fromVersion", { version: displayAppVersion() })
    : t("updates.availableItems", { items: updateSummary() });
  const dismiss = () => {
    const run = visibleUpdateRun();
    if (run) return run.phase === "finished" ? dismissUpdates : undefined;
    return updateNoticeShown() ? dismissUpdateNotice : undefined;
  };
  return (
    <View class="gap-3 p-3.5" testID="updates-panel">
      <View class="gap-0.5">
        <View class="h-5 min-w-0 flex-row items-center gap-2">
          <Txt weight="medium" lines={1} grow tabular>
            {t("updates.summaryApp", { version: visibleUpdateRun()?.appTarget ?? updates().appTarget ?? updates().target })}
          </Txt>
          <If when={dismiss()}>
            {(run) => (
              <MicroButton testID="updates-dismiss" round icon="close" label={t("updates.dismiss")} tip={{ placement: "top" }} onPress={() => {
                run()();
                props.close();
              }} />
            )}
          </If>
        </View>
        <StatusLine status={status()} hint={hint()} multiline={isNarrow()} />
      </View>
      <If when={updateRows().length > 0}>
        <Scroll scrollbar={scrollbarTheme} smoothWheel class="min-h-0 max-h-44 shrink"><UpdateMachines testID="updates-machines" /></Scroll>
      </If>
      <View class="flex-row items-center justify-end gap-1.5">
        <UpdateActions testID="updates-action" first={props.first} close={props.close} />
      </View>
    </View>
  );
}
