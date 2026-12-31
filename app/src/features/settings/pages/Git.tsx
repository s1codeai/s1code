import { computed, resource, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../../i18n/format";
import { persist } from "../../../shared/feedback";
import { isOnline } from "../../../store/session";
import { discoverSourceControl, saveGitFetchInterval, updateSettingsIn } from "../../../store/settings";
import type { SourceControlGitHubView, SourceControlWritingStyleMode } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { SettingGroup, SettingRow, SettingsHeader } from "../../../ui/Setting";
import { SkeletonBar, SkeletonIcon } from "../../../ui/Skeleton";
import { warningStatus } from "../../../ui/Status";
import { TextField } from "../../../ui/TextField";
import { scopedSettings, settingsTarget, settingsWritable } from "../../environments/target";
import { mergeOptions, saveAgentCredits, saveMergeMethod } from "../projects/overrides";
import { Row, SegmentedRow, SelectRow, settingText, SwitchRow } from "../rows";
import { SettingsScope } from "../SettingsScope";
import { targetRow } from "../navigation";
import { TextModelRow } from "../TextModelRow";
import { GitHubAppSignIn, githubAppEntry } from "./GitHubAppSignIn";
import { settingCell } from "../../../ui/styles";

const rows = {
  style: settingText("settings.commit.style", {
    aliases: ["settings.commit.repository", "settings.commit.conventional", "settings.commit.custom"],
    keywords: ["commit writing", "提交写作", "pull request writing"],
  }),
  writer: settingText("settings.commit.writer", { keywords: ["model"] }),
  mergeMethod: settingText("settings.repository.mergeMethod", { keywords: ["Git", "GitHub", "merge", "pull request"] }),
  agentCredits: settingText("settings.repository.agentCredits", { keywords: ["Git", "GitHub", "merge", "commit", "squash"] }),
  templates: settingText("settings.commit.followPrTemplates"),
  reviewGuides: settingText("settings.commit.reviewGuides", { keywords: ["PR guide", "pull request guide", "导览"] }),
  autoPull: settingText("settings.autoPull", { keywords: ["pull", "fast forward"] }),
  fetch: settingText("settings.gitFetch", { keywords: ["Git", "fetch"] }),
  github: settingText("settings.git.github", { keywords: ["gh", "account", "token"] }),
};

export const gitSettingsPage = settingText("settings.page.git", { keywords: ["source control", "源代码管理", "源码托管"] });
export const gitRows = () => [...Object.values(rows), ...(scopedSettings().githubAppConfigured ? [githubAppEntry] : [])];

const writable = () => settingsWritable();

const wireModes: Record<SourceControlWritingStyleMode, string> = {
  repoConventions: "repo_conventions",
  conventionalCommits: "conventional_commits",
  custom: "custom",
};

const styleHints: Record<SourceControlWritingStyleMode, () => string> = {
  repoConventions: () => t("settings.commit.repositoryHint"),
  conventionalCommits: () => t("settings.commit.conventionalHint"),
  custom: () => t("settings.commit.customHint"),
};

function Commits() {
  const mode = () => scopedSettings().sourceControlWritingMode;
  const custom = computed(() => mode() === "custom");
  const style = (change: { mode?: string; custom_instructions?: string }) => updateSettingsIn(settingsTarget(), { source_control_writing_style: change });
  return (
    <SettingGroup label={t("settings.git.commits")}>
      <SegmentedRow<SourceControlWritingStyleMode>
        entry={rows.style}
        description={styleHints[mode()]()}
        testID="setting-commit-style"
        value={mode()}
        disabled={!writable()}
        options={[
          { value: "repoConventions", label: t("settings.commit.repository") },
          { value: "conventionalCommits", label: t("settings.commit.conventional") },
          { value: "custom", label: t("settings.commit.custom") },
        ]}
        save={(value) => style({ mode: wireModes[value] })}
        body={custom() ? (
          <TextField
            testID="setting-commit-custom-instructions"
            width="full"
            multiline
            label={t("settings.commit.customLabel")}
            placeholder={t("settings.commit.customPlaceholder")}
            value={scopedSettings().sourceControlCustomInstructions}
            disabled={!writable()}
            onCommit={(value) => persist(style({ custom_instructions: value }))}
          />
        ) : undefined}
      />
      <TextModelRow
        entry={rows.writer}
        testID="setting-commit-writer-model"
        field="source_control_writer_model_selection"
        selection={scopedSettings().sourceControlWriterModelSelection}
        fallback={t("settings.textModel.sameAsTitles")}
      />
    </SettingGroup>
  );
}

function PullRequests() {
  return (
    <SettingGroup label={t("settings.diffs.pullRequests")}>
      <SelectRow
        entry={rows.mergeMethod}
        testID="setting-default-merge-method"
        disabled={!writable()}
        value={scopedSettings().defaultMergeMethod}
        options={mergeOptions()}
        save={(value) => saveMergeMethod(settingsTarget(), value)}
      />
      <SwitchRow
        entry={rows.agentCredits}
        description={t("settings.repository.agentCreditsHint")}
        testID="setting-remove-agent-credits"
        checked={scopedSettings().removeAgentCreditsOnMerge}
        disabled={!writable()}
        save={(checked) => saveAgentCredits(settingsTarget(), checked)}
      />
      <SwitchRow
        entry={rows.templates}
        testID="setting-follow-pr-templates"
        checked={scopedSettings().followChangeRequestTemplates}
        disabled={!writable()}
        save={(value) => updateSettingsIn(settingsTarget(), { source_control_writing_style: { follow_change_request_templates: value } })}
      />
      <SwitchRow
        entry={rows.reviewGuides}
        testID="setting-review-guides"
        description={t("settings.commit.reviewGuidesHint")}
        checked={scopedSettings().reviewGuidesEnabled}
        disabled={!writable()}
        save={(value) => updateSettingsIn(settingsTarget(), { review_guides_enabled: value })}
      />
    </SettingGroup>
  );
}

const fetchChoices = [30, 60, 300, 900, 0];

function fetchLabel(seconds: number): string {
  if (seconds === 0) return t("settings.off");
  if (seconds % 60 === 0) return tn("settings.gitFetch.minutes", seconds / 60);
  return tn("settings.gitFetch.seconds", seconds);
}

function Repositories() {
  const seconds = () => scopedSettings().automaticGitFetchSeconds;
  const choices = () => fetchChoices.includes(seconds()) ? fetchChoices : [seconds(), ...fetchChoices];
  return (
    <SettingGroup label={t("settings.repository.title")}>
      <SwitchRow
        entry={rows.autoPull}
        description={t("settings.autoPullHint")}
        testID="settings-auto-pull"
        checked={scopedSettings().defaultAutoPull}
        disabled={!writable()}
        save={(checked) => updateSettingsIn(settingsTarget(), { default_auto_pull: checked })}
      />
      <SelectRow
        entry={rows.fetch}
        testID="setting-git-fetch-interval"
        value={String(seconds())}
        disabled={!writable()}
        options={choices().map((value) => ({ value: String(value), label: fetchLabel(value) }))}
        save={(value) => saveGitFetchInterval(settingsTarget(), Number(value))}
      />
    </SettingGroup>
  );
}

function githubSource(github: SourceControlGitHubView): string {
  if (github.environmentVariable) return t("settings.sourceControl.environmentToken", { variable: github.environmentVariable });
  const account = github.account && github.host
    ? t("settings.sourceControl.accountOnHost", { account: github.account, host: github.host })
    : github.account;
  return account ? t("settings.git.cliAccount", { account }) : t("settings.sourceControl.cliAccount");
}

function githubProblem(github: SourceControlGitHubView): string {
  if (github.auth === "unknown") return t("settings.sourceControl.authUnknown");
  return github.cli.installed ? t("settings.git.signedOutLogin") : t("settings.git.signedOutInstall");
}

function GitHubRow(props: { github: SourceControlGitHubView; again: JSX.Element }) {
  const signedIn = computed(() => props.github.auth === "authenticated");
  return (
    <Row entry={rows.github} testID="settings-source-control-github" description={signedIn() ? githubSource(props.github) : undefined}
      status={signedIn() ? null : warningStatus(githubProblem(props.github))}>
      {signedIn() ? undefined : props.again}
    </Row>
  );
}

function GitHubGroup(props: { envId: string }) {
  const online = () => isOnline(props.envId);
  const scan = resource(online, (ready) => ready ? discoverSourceControl(props.envId) : undefined);
  const result = () => online() && !scan()?.error ? scan() : undefined;
  const requested = () => targetRow() === githubAppEntry.id ? githubAppEntry : rows.github;
  const again = () => (
    <Button variant="outline" label={t("settings.git.scanAgain")} testID="settings-source-control-scan"
      disabled={!online() || scan.loading()} busy={scan.loading()} onPress={() => scan.refetch()} />
  );
  return (
    <SettingGroup label={t("settings.git.accounts")}>
      <If when={!online()}><Row entry={requested()} title={t("settings.sourceControl.offline")} /></If>
      <If when={online() && scan.loading() && !scan()}>
        <View testID="settings-source-control-loading" accessibilityLabel={t("settings.sourceControl.scanning")}
          class={`min-h-11 flex-row items-center gap-3 py-2.5 ${settingCell}`}>
          <SkeletonIcon />
          <View class="flex-1 gap-1.5">
            <SkeletonBar class="h-2 w-20" />
            <SkeletonBar class="h-2 w-32" />
          </View>
        </View>
      </If>
      <If when={online() && !scan.loading() && !result()?.github}>
        <Row entry={requested()} title={t("settings.sourceControl.scanFailed")}>{again()}</Row>
      </If>
      <If when={result()?.git?.installed === false}>
        <SettingRow title={t("settings.sourceControl.git")} testID="settings-source-control-git"
          status={warningStatus(t("settings.sourceControl.installGit"))}>{again()}</SettingRow>
      </If>
      <If when={result()?.github}>{(github) => (
        <>
          <If when={!github().appSession}>
            <GitHubRow github={github()} again={again()} />
          </If>
          <If when={github().appSignIn || github().appSession} else={
            <If when={targetRow() === githubAppEntry.id}>
              <Row entry={githubAppEntry} description={t("settings.githubApp.unsupported")} />
            </If>
          }>
            <GitHubAppSignIn envId={props.envId} entry={github().appSession ? requested() : githubAppEntry}
              signedIn={github().appSession} account={github().account} onChanged={() => scan.refetch()} />
          </If>
        </>
      )}</If>
    </SettingGroup>
  );
}

export function GitPage() {
  return (
    <View testID="settings-page-git">
      <SettingsHeader title={gitSettingsPage.label()} trailing={<SettingsScope />} />
      <Commits />
      <PullRequests />
      <Repositories />
      <Each of={[settingsTarget()]} key={(id) => id}>
        {(envId) => <GitHubGroup envId={envId()} />}
      </Each>
    </View>
  );
}
