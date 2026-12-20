import { signal } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../../lib/reactive";
import { Chevron } from "../../../ui/motion";
import { hasPermission, settingsIn } from "../../../store/session";
import { saveWorktreeCleanup } from "../../../store/worktrees";
import type { ActionResult, WorktreeKeepWhen } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { Select } from "../../../ui/Select";
import { SettingGroup, SettingRow } from "../../../ui/Setting";
import { Switch } from "../../../ui/Switch";
import { TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { errorStatus, warningStatus } from "../../../ui/Status";
import { failureSlot } from "../../../ui/failure";
import { persist, report } from "../../../shared/feedback";
import { settingText, Target } from "../rows";

export const cleanupEntry = settingText("worktree.cleanup.label", {
  aliases: ["worktree.cleanup.onDelete", "worktree.cleanup.onMerge", "worktree.cleanup.afterDays", "worktree.cache.idleRule", "worktree.budget.rule", "worktree.cleanup.deleteNow"],
});

type RetentionUnit = "days" | "budget";

const retentionUnits: Record<RetentionUnit, { max: number; fallback: number; hint: () => string; offHint: () => string; invalid: () => string }> = {
  days: {
    max: 3650, fallback: 8, hint: () => t("worktree.cleanup.daysHint"), offHint: () => t("worktree.cleanup.daysOffHint"), invalid: () => t("worktree.cleanup.invalidDays"),
  },
  budget: {
    max: 1_000_000, fallback: 20, hint: () => t("worktree.budget.hint"), offHint: () => t("worktree.budget.offHint"), invalid: () => t("worktree.budget.invalid"),
  },
};

function RetentionRule(props: {
  label: string;
  minimum: number;
  unit: RetentionUnit;
  fieldTestID: string;
  switchTestID?: string;
  value?: number | null;
  disabled: boolean;
  save: (value: number | null) => Promise<ActionResult>;
}) {
  const draft = signal(false);
  const refused = failureSlot();
  const unit = () => retentionUnits[props.unit];
  const enabled = () => props.value != null || draft();
  watch(() => props.value != null, (saved) => {
    if (saved) draft.set(false);
  });
  const save = (value: string) => {
    const days = Number(value.trim());
    if (!value.trim() || !Number.isInteger(days) || days < props.minimum || days > unit().max) {
      report({ ok: false }, unit().invalid);
      return;
    }
    persist(props.save(days));
  };
  const toggle = (on: boolean) => {
    draft.set(on);
    const pending = props.save(on ? unit().fallback : null);
    pending.then((result) => {
      if (!result.ok) draft.set(false);
    }, () => draft.set(false));
    persist(pending);
  };
  return (
    <SettingRow title={props.label} description={enabled() ? unit().hint() : unit().offHint()} status={errorStatus(refused.text())}>
      <If when={enabled()} else={<Txt size="small" tone="3">{t("worktree.cleanup.off")}</Txt>}>
        <TextField testID={props.fieldTestID}
          width="small" label={props.label} value={String(props.value ?? unit().fallback)} placeholder=""
          disabled={props.disabled} autoFocus={draft()} submitOnly failure={refused} onCommit={save} />
      </If>
      <Switch testID={props.switchTestID} label={props.label} checked={enabled()} disabled={props.disabled} onChange={toggle} />
    </SettingRow>
  );
}

export function CleanupRules(props: { envId: string; busy: boolean; run: () => void }) {
  const rules = () => settingsIn(props.envId).worktreeCleanup;
  const disabled = () => !hasPermission(props.envId, "settingsWrite") || props.busy;
  const advanced = signal(false);
  return (
    <Target entry={cleanupEntry}>
    <SettingGroup label={t("worktree.cleanup.label")}>
      <SettingRow title={t("worktree.cleanup.onDelete")}>
        <Switch testID="worktree-cleanup-on-delete" label={t("worktree.cleanup.onDelete")} disabled={disabled()}
          checked={rules().onDelete} onChange={(onDelete) => persist(saveWorktreeCleanup(props.envId, { onDelete }))} />
      </SettingRow>
      <SettingRow title={t("worktree.cleanup.onMerge")}>
        <Switch label={t("worktree.cleanup.onMerge")} disabled={disabled()}
          checked={rules().onMerge} onChange={(onMerge) => persist(saveWorktreeCleanup(props.envId, { onMerge }))} />
      </SettingRow>
      <RetentionRule label={t("worktree.cleanup.afterDays")} unit="days" fieldTestID="worktree-cleanup-after-days"
        switchTestID="worktree-cleanup-enable-inactive" minimum={1} value={rules().afterDays}
        disabled={disabled()} save={(afterDays) => saveWorktreeCleanup(props.envId, { afterDays })} />
      <RetentionRule label={t("worktree.cache.idleRule")} unit="days" fieldTestID="worktree-cache-idle-days"
        switchTestID="worktree-cache-idle" minimum={1}
        value={rules().cacheAfterDays} disabled={disabled()}
        save={(cacheAfterDays) => saveWorktreeCleanup(props.envId, { cacheAfterDays })} />
      <RetentionRule label={t("worktree.budget.rule")} unit="budget" fieldTestID="worktree-budget-days"
        switchTestID="worktree-budget" minimum={1}
        value={rules().storageBudgetGb} disabled={disabled()}
        save={(storageBudgetGb) => saveWorktreeCleanup(props.envId, { storageBudgetGb })} />
      <SettingRow title={t("worktree.cleanup.advanced")} testID="worktree-cleanup-advanced" dense
        onPress={() => advanced.update((open) => !open)}>
        <Chevron open={advanced()} size={14} />
      </SettingRow>
      <If when={advanced()}>
        <RetentionRule label={t("worktree.cleanup.afterSettledDays")} unit="days" fieldTestID="worktree-cleanup-settled-days"
          minimum={0} value={rules().settledAfterDays}
          disabled={disabled()} save={(settledAfterDays) => saveWorktreeCleanup(props.envId, { settledAfterDays })} />
      <SettingRow title={t("worktree.cleanup.onUnchanged")} description={t("worktree.cleanup.unchangedHint")}>
        <Switch label={t("worktree.cleanup.onUnchanged")} disabled={disabled()}
          checked={rules().unchanged} onChange={(unchanged) => persist(saveWorktreeCleanup(props.envId, { unchanged }))} />
      </SettingRow>
      <SettingRow title={t("worktree.cleanup.keepWhen")} description={t("worktree.cleanup.keepWhenHint")}
        status={rules().keepWhen === "trackedChanges" ? warningStatus(t("worktree.cleanup.trackedHint")) : null}>
        <Select<WorktreeKeepWhen> value={rules().keepWhen} label={t("worktree.cleanup.keepWhen")} disabled={disabled()}
          options={[
            { value: "anyLocalFiles", label: t("worktree.cleanup.anyFiles") },
            { value: "uncommittedChanges", label: t("worktree.cleanup.uncommitted") },
            { value: "trackedChanges", label: t("worktree.cleanup.tracked") },
          ]}
          onChange={(keepWhen) => persist(saveWorktreeCleanup(props.envId, { keepWhen }))} />
      </SettingRow>
      </If>
      <SettingRow title={t("worktree.cleanup.deleteNow")}>
        <Button variant="outline" testID="worktree-cleanup-run" disabled={props.busy || !hasPermission(props.envId, "maintain") || !rules().enabled}
          label={props.busy ? t("worktree.cleanup.deleting") : t("worktree.cleanup.deleteNow")} onPress={props.run} />
      </SettingRow>
    </SettingGroup>
    </Target>
  );
}
