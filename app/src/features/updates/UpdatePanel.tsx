import { computed, inputModality, Scroll, View, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { EnvIndicator } from "../../shared/EnvIndicator";
import { dismissUpdates, updates } from "../../store/updates";
import { Button } from "../../ui/Button";
import { ControlRow } from "../../ui/ControlRow";
import { MicroButton } from "../../ui/IconButton";
import { isNarrow } from "../../ui/layout";
import { scrollbarTheme } from "../../ui/scrollbar";
import { StatusLine } from "../../ui/Status";
import { Txt } from "../../ui/Txt";
import { updateAction, updateLabels } from "./actions";
import { dismissUpdateNotice, updateNoticeShown } from "./notice";
import { panelStatus, runClock, updateRows, visibleUpdateRun, type UpdateRow } from "./progress";
import { whatsNew } from "./results";

export function UpdateMachines(props: { testID: string; rows: UpdateRow[] }) {
  return (
    <View class="gap-1" testID={props.testID} accessibilityLabel={t("updates.machines")}>
      <Each of={props.rows} key={(row) => row.id}>{(row) => (
        <View class="h-5 min-w-0 flex-row items-center gap-2" testID={`update-machine-${row().id}`}>
          <EnvIndicator envId={row().id} />
          <Txt size="small" tone="2" grow lines={1}>{row().name}</Txt>
          <View class="min-w-0 max-w-[62%] shrink-0"><StatusLine status={row().status} /></View>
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
      icon={action().icon} label={action().label} labels={updateLabels()} steady busy={action().busy} disabled={!action().press} onPress={press} />
  );
}

export function UpdateNotes(props: { variant: "ghost" | "outline"; close?: () => void }) {
  const notes = () => updates().appTarget ? updates().appNotes?.trim() || undefined : undefined;
  return (
    <If when={notes()}>
      {(text) => (
        <Button testID="updates-notes" variant={props.variant} label={t("updates.whatsNew")} onPress={() => {
          whatsNew.set({ version: updates().appTarget ?? undefined, notes: text() });
          props.close?.();
        }} />
      )}
    </If>
  );
}

export function UpdatePanel(props: { close: () => void; first?: (button: ViewRef) => void }) {
  const now = runClock();
  const rows = computed(() => updateRows(now()));
  const dismiss = () => {
    const run = visibleUpdateRun();
    if (run) return run.phase === "finished" ? dismissUpdates : undefined;
    return updateNoticeShown() ? dismissUpdateNotice : undefined;
  };
  return (
    <View class="gap-2 p-3" testID="updates-panel">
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
      <If when={rows().length > 0}>
        <Scroll scrollbar={scrollbarTheme} smoothWheel class="min-h-0 max-h-44 shrink"><UpdateMachines testID="updates-machines" rows={rows()} /></Scroll>
      </If>
      <ControlRow height={24} spacing="buttons" fit="shrink">
        <View class="min-w-0 flex-1 flex-row">
          <If when={panelStatus(now(), rows())} else={<View class="-ml-2"><UpdateNotes variant="ghost" close={props.close} /></View>}>
            {(status) => <StatusLine status={status()} multiline={isNarrow()} />}
          </If>
        </View>
        <UpdateButton testID="updates-action" first={props.first} close={props.close} />
      </ControlRow>
    </View>
  );
}
