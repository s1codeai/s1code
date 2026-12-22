import { View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../../i18n/format";
import { settingsSubpage } from "../../../shared/dialogs";
import { failureText } from "../../../shared/failures";
import { persist, report } from "../../../shared/feedback";
import { saveChatDefaults, saveWorktreesDirectory, updateSettingsIn } from "../../../store/settings";
import type { BranchNamingMode, FailureCode, WorktreeKeepWhen, WorktreeSubmodules } from "../../../store/types";
import { saveWorktreeCleanup, supportsAutomaticCleanup } from "../../../store/worktrees";
import { Button } from "../../../ui/Button";
import { failureSlot } from "../../../ui/failure";
import type { SelectOption } from "../../../ui/Select";
import { RowEnd, SettingGroup, SettingsHeader } from "../../../ui/Setting";
import { errorStatus, warningStatus } from "../../../ui/Status";
import { Switch } from "../../../ui/Switch";
import { TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { scopedSettings, settingsTarget, settingsWritable } from "../../environments/target";
import { branchNamingFields } from "../BranchNamingFields";
import { openSubpage } from "../navigation";
import { branchNamingOptions } from "../projects/overrides";
import { LinkRow, Row, SegmentedRow, SelectRow, settingText, SwitchRow } from "../rows";
import { SettingsScope } from "../SettingsScope";
import { SubpageHeader } from "../SubpageHeader";
import { WorktreeManagement } from "./WorktreeManagement";

const rows = {
  location: settingText("settings.worktree.location", { aliases: ["settings.worktree.resetLocation"] }),
  origin: settingText("settings.worktree.fromRemote", { aliases: ["new.worktree.startFromOrigin"] }),
  branches: settingText("settings.branchNaming", {
    aliases: ["settings.branchNamingPrefix", "settings.branchNamingInstructions", "settings.branchNamingSemantic"],
  }),
  submodules: settingText("settings.worktree.submodules", { keywords: ["git", "submodule", "recursive", "top-level"] }),
  auto: settingText("settings.worktree.auto", { keywords: ["clean up", "delete", "disk"] }),
  rules: settingText("settings.worktree.rules"),
  budget: settingText("settings.worktree.limit", { aliases: ["worktree.budget.cause"], keywords: ["GB"] }),
  list: settingText("settings.worktree.all", { aliases: ["settings.worktree.manage", "worktree.bulk.open"] }),
};

const ruleRows = {
  onDelete: settingText("settings.worktree.rule.onDelete", { subpage: { kind: "cleanupRules" } }),
  onMerge: settingText("settings.worktree.rule.onMerge", { subpage: { kind: "cleanupRules" } }),
  unchanged: settingText("settings.worktree.rule.unchanged", { subpage: { kind: "cleanupRules" } }),
  settled: settingText("settings.worktree.rule.settled", { subpage: { kind: "cleanupRules" } }),
  inactive: settingText("settings.worktree.rule.inactive", { subpage: { kind: "cleanupRules" } }),
  keep: settingText("settings.worktree.rule.keep", { subpage: { kind: "cleanupRules" } }),
  cache: settingText("settings.worktree.rule.cache", { subpage: { kind: "cleanupRules" } }),
};

export const worktreeRows = () => [...Object.values(rows), ...Object.values(ruleRows)];
export const worktreeGitRows = () => [rows.branches, rows.submodules];

const submoduleWire: Record<WorktreeSubmodules, string> = { recursive: "recursive", topLevel: "top-level", none: "none" };
const parent = () => t("settings.page.worktrees");
const cleanup = () => scopedSettings().worktreeCleanup;
const cleanupReady = () => supportsAutomaticCleanup(settingsTarget());
const cleanupBlocked = () => !settingsWritable() || !cleanupReady();
const saveRules = (patch: Parameters<typeof saveWorktreeCleanup>[1]) => saveWorktreeCleanup(settingsTarget(), patch);

function Location() {
  const refused = failureSlot();
  const wording = (code: FailureCode | null | undefined) =>
    code === "invalidParams" ? t("settings.worktree.invalidLocation") : failureText(code);
  const save = (value: string) => persist(saveWorktreesDirectory(settingsTarget(), value), wording);
  return (
    <Row entry={rows.location} status={errorStatus(refused.text())}>
      <TextField testID="worktrees-location" label={rows.location.label()} placeholder={t("settings.worktree.defaultLocation")}
        value={scopedSettings().worktreesDirectory} width="small" mono disabled={!settingsWritable()} failure={refused} onCommit={save} />
      <If when={scopedSettings().worktreesDirectory !== ""}>
        <RowEnd><Button label={t("settings.worktree.reset")} accessibilityLabel={t("settings.worktree.resetLocation")}
          testID="worktrees-location-reset" disabled={!settingsWritable()} onPress={() => save("")} /></RowEnd>
      </If>
    </Row>
  );
}

function BranchNames() {
  const mode = () => scopedSettings().branchNamingMode;
  const save = (patch: Record<string, unknown>) => updateSettingsIn(settingsTarget(), { branch_naming: patch });
  const fields = branchNamingFields({
    mode,
    prefix: () => scopedSettings().branchNamePrefix,
    instructions: () => scopedSettings().branchNameInstructions,
    disabled: () => !settingsWritable(),
    save,
  });
  return (
    <SegmentedRow<BranchNamingMode>
      entry={rows.branches}
      description={fields.example()}
      testID="setting-branch-naming-mode"
      value={mode()}
      disabled={!settingsWritable()}
      options={branchNamingOptions()}
      save={(value) => save({ mode: value })}
      body={fields.body()}
    />
  );
}

const budgetRange = { min: 1, max: 1_000_000, fallback: 20 };

function DiskLimit() {
  const refused = failureSlot();
  const limit = () => cleanup().storageBudgetGb;
  const save = (value: string) => {
    const size = Number(value.trim());
    if (!Number.isInteger(size) || size < budgetRange.min || size > budgetRange.max) {
      report({ ok: false }, () => t("worktree.budget.invalid"));
      return;
    }
    persist(saveRules({ storageBudgetGb: size }));
  };
  return (
    <Row entry={rows.budget} description={t("settings.worktree.limitHint")} status={errorStatus(refused.text())}>
      <If when={limit() != null}>
        <TextField testID="worktree-budget-days" width="tiny" label={rows.budget.label()} value={String(limit() ?? budgetRange.fallback)} placeholder=""
          disabled={cleanupBlocked()} submitOnly failure={refused} onCommit={save} />
        <Txt size="small" tone="3">{t("settings.worktree.gigabytes")}</Txt>
      </If>
      <Switch testID="worktree-budget" label={rows.budget.label()} checked={limit() != null} disabled={cleanupBlocked()}
        onChange={(on) => persist(saveRules({ storageBudgetGb: on ? budgetRange.fallback : null }))} />
    </Row>
  );
}

function rulesOn(): number {
  const rules = cleanup();
  return [rules.onDelete, rules.onMerge, rules.unchanged, rules.settledAfterDays != null, rules.afterDays != null, rules.cacheAfterDays != null]
    .filter(Boolean).length;
}

function MainPage() {
  return (
    <View testID="settings-page-worktrees">
      <SettingsHeader title={parent()} trailing={<SettingsScope />} />
      <SettingGroup label={t("settings.worktree.creation")}>
        <Location />
        <SwitchRow entry={rows.origin} description={t("settings.worktree.fromRemoteHint")} testID="setting-worktrees-start-from-origin"
          checked={scopedSettings().newWorktreesStartFromOrigin} disabled={!settingsWritable()}
          save={(checked) => saveChatDefaults(settingsTarget(), { start_from_origin: checked })} />
        <BranchNames />
        <SelectRow<WorktreeSubmodules>
          entry={rows.submodules}
          testID="setting-worktree-submodules"
          value={scopedSettings().worktreeSubmodules}
          disabled={!settingsWritable()}
          options={[
            { value: "recursive", label: t("settings.worktree.submodulesRecursive") },
            { value: "topLevel", label: t("settings.worktree.submodulesTopLevel") },
            { value: "none", label: t("settings.worktree.submodulesSkip") },
          ]}
          save={(mode) => updateSettingsIn(settingsTarget(), { worktree_submodules: submoduleWire[mode] })}
        />
      </SettingGroup>
      <SettingGroup label={t("settings.worktree.disk")}>
        <SwitchRow entry={rows.auto} testID="worktree-cleanup-auto"
          description={cleanupReady() ? t("settings.worktree.autoHint") : t("settings.worktree.autoUnsupported")}
          checked={cleanupReady() && cleanup().auto} disabled={cleanupBlocked()} save={(auto) => saveRules({ auto })} />
        <LinkRow entry={rows.rules} testID="worktree-cleanup-rules" disabled={!cleanupReady()}
          detail={cleanupReady() ? tn("settings.worktree.rulesOn", rulesOn()) : undefined}
          onPress={() => openSubpage({ kind: "cleanupRules" })} />
        <DiskLimit />
        <LinkRow entry={rows.list} testID="worktree-list-open" onPress={() => openSubpage({ kind: "worktreeList" })} />
      </SettingGroup>
    </View>
  );
}

const never = "never";

function dayOptions(days: number[], current: number | null | undefined, label: (days: number) => string): SelectOption[] {
  const choices = current == null || days.includes(current) ? days : [...days, current].sort((a, b) => a - b);
  return [{ value: never, label: t("settings.never") }, ...choices.map((value) => ({ value: String(value), label: label(value) }))];
}

const daysOf = (value: string) => value === never ? null : Number(value);
const afterDays = (days: number) => days === 0 ? t("settings.worktree.rightAway") : tn("settings.worktree.afterDays", days);

function RulesPage() {
  const rules = cleanup;
  return (
    <View testID="settings-page-worktrees">
      <SubpageHeader parent={parent()} title={t("settings.worktree.rulesTitle")} trailing={<SettingsScope />} />
      <SettingGroup label={t("settings.worktree.rule.remove")}>
        <SwitchRow entry={ruleRows.onDelete} testID="worktree-cleanup-on-delete" checked={rules().onDelete} disabled={cleanupBlocked()}
          save={(onDelete) => saveRules({ onDelete })} />
        <SwitchRow entry={ruleRows.onMerge} testID="worktree-cleanup-on-merge" checked={rules().onMerge} disabled={cleanupBlocked()}
          save={(onMerge) => saveRules({ onMerge })} />
        <SwitchRow entry={ruleRows.unchanged} testID="worktree-cleanup-unchanged" checked={rules().unchanged} disabled={cleanupBlocked()}
          save={(unchanged) => saveRules({ unchanged })} />
        <SelectRow entry={ruleRows.settled} testID="worktree-cleanup-settled-days" value={String(rules().settledAfterDays ?? never)} disabled={cleanupBlocked()}
          options={dayOptions([0, 1, 3, 7, 14, 30], rules().settledAfterDays, afterDays)} save={(value) => saveRules({ settledAfterDays: daysOf(value) })} />
        <SelectRow entry={ruleRows.inactive} testID="worktree-cleanup-after-days" value={String(rules().afterDays ?? never)} disabled={cleanupBlocked()}
          options={dayOptions([7, 14, 30, 60, 90], rules().afterDays, afterDays)} save={(value) => saveRules({ afterDays: daysOf(value) })} />
      </SettingGroup>
      <SettingGroup label={t("settings.worktree.rule.always")}>
        <SelectRow<WorktreeKeepWhen> entry={ruleRows.keep} testID="worktree-cleanup-keep-when" value={rules().keepWhen} disabled={cleanupBlocked()}
          status={rules().keepWhen === "trackedChanges" ? warningStatus(t("worktree.cleanup.trackedHint")) : null}
          options={[
            { value: "anyLocalFiles", label: t("worktree.cleanup.anyFiles") },
            { value: "uncommittedChanges", label: t("worktree.cleanup.uncommitted") },
            { value: "trackedChanges", label: t("worktree.cleanup.tracked") },
          ]}
          save={(keepWhen) => saveRules({ keepWhen })} />
        <SelectRow entry={ruleRows.cache} testID="worktree-cache-idle-days" value={String(rules().cacheAfterDays ?? never)} disabled={cleanupBlocked()}
          options={dayOptions([1, 3, 8, 14, 30], rules().cacheAfterDays, afterDays)} save={(value) => saveRules({ cacheAfterDays: daysOf(value) })} />
      </SettingGroup>
      <View class="px-3 pt-2"><Txt size="small" tone="3">{t("settings.worktree.autoHint")}</Txt></View>
    </View>
  );
}

function ListPage(props: { path?: string }) {
  return (
    <View testID="settings-page-worktrees">
      <WorktreeManagement parent={parent()} title={rows.list.label()} path={props.path} />
    </View>
  );
}

export function WorktreesPage() {
  const list = () => {
    const subpage = settingsSubpage();
    return subpage?.kind === "worktreeList" ? subpage : undefined;
  };
  return (
    <If when={list()} else={
      <If when={settingsSubpage()?.kind === "cleanupRules"} else={<MainPage />}><RulesPage /></If>
    }>
      {(subpage) => <ListPage path={subpage().path} />}
    </If>
  );
}
