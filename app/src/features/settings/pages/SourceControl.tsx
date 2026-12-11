import { resource, View } from "nsh";
import { t } from "nsh/i18n";
import { discoverSourceControl } from "../../../store/settings";
import { isOnline } from "../../../store/session";
import { scopedSettings, settingsProject, settingsProjectId, settingsTarget } from "../../environments/target";
import { SettingsScope } from "../SettingsScope";
import type { SourceControlAuthStatus, SourceControlGitHubView, SourceControlToolView } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { Glyph } from "../../../ui/Glyph";
import { Icon } from "../../../ui/Icon";
import { SettingBlock, SettingGroup, SettingRow, SettingsHeader } from "../../../ui/Setting";
import { Txt } from "../../../ui/Txt";
import { targetRow } from "../navigation";
import { Row, settingText, Target } from "../rows";
import { SettingDisclosure } from "../SettingDisclosure";
import { CommitWriting, commitWritingRows } from "./CommitWriting";
import { GitFetchInterval, gitFetchIntervalEntry } from "./GitFetch";
import { GitHubAppSignIn, githubAppEntry } from "./GitHubAppSignIn";
import { RepositoryDefaults, repositoryDefaultsRows, repositoryScope } from "./RepositoryDefaults";

const gitEntry = settingText("settings.sourceControl.git");
const githubEntry = settingText("settings.sourceControl.github", { keywords: ["gh", "account", "token"] });

export const sourceControlRows = () => [
  gitEntry, githubEntry, gitFetchIntervalEntry, ...(scopedSettings().githubAppConfigured ? [githubAppEntry] : []),
  ...repositoryDefaultsRows, ...commitWritingRows(),
];

const authLabels: Record<SourceControlAuthStatus, () => string> = {
  authenticated: () => t("settings.sourceControl.signedIn"),
  unauthenticated: () => t("settings.sourceControl.signedOut"),
  unknown: () => t("settings.sourceControl.authUnknown"),
};

function ToolStatus(props: { available: boolean; label: string }) {
  return (
    <View class="flex-row items-center gap-1.5">
      <Glyph kind={props.available ? "success" : "warning"} />
      <Txt size="small" tone="3">{props.label}</Txt>
    </View>
  );
}

function toolVersion(tool: SourceControlToolView) {
  return tool.version ? t("settings.sourceControl.version", { version: tool.version }) : undefined;
}

function githubAccount(github: SourceControlGitHubView) {
  if (github.account && github.host) {
    return t("settings.sourceControl.accountOnHost", { account: github.account, host: github.host });
  }
  return github.account;
}

function DiscoverySkeleton() {
  return (
    <View class="mx-3 min-h-11 flex-row items-center gap-3 py-2.5">
      <View class="size-4 rounded-(--radius-row) bg-surface-3" />
      <View class="flex-1 gap-1.5">
        <View class="h-2 w-20 rounded-full bg-surface-3" />
        <View class="h-2 w-32 rounded-full bg-surface-3" />
      </View>
      <View class="h-2 w-16 rounded-full bg-surface-3" />
    </View>
  );
}

function GitHubRow(props: { envId: string; github: SourceControlGitHubView; onChanged: () => void }) {
  const available = () => props.github.auth === "authenticated";
  return (
    <Target entry={githubEntry}>
      <SettingDisclosure title={githubEntry.label()} leading={<Icon name="web" tone="3" />}
        detail={toolVersion(props.github.cli) ?? (props.github.cli.installed
          ? t("settings.sourceControl.installed") : t("settings.sourceControl.ghMissing"))}
        showDetailWhenOpen
        status={<ToolStatus available={available()} label={authLabels[props.github.auth]()} />}
        testID="settings-source-control-github" keepMounted
        targeted={targetRow() === githubEntry.id || targetRow() === githubAppEntry.id}>
        <SettingBlock>
          <If when={githubAccount(props.github)}>
            {(account) => <Txt size="small" tone="3">{account()}</Txt>}
          </If>
          <If when={props.github.environmentVariable}>{(variable) =>
            <Txt size="small" tone="3">{t("settings.sourceControl.environmentToken", { variable: variable() })}</Txt>
          }</If>
          <If when={available() && !props.github.appSession && !props.github.environmentVariable}>
            <Txt size="small" tone="3">{t("settings.sourceControl.cliAccount")}</Txt>
          </If>
          <If when={props.github.cli.installed && props.github.auth !== "authenticated"}>
            <Txt size="small" tone="3">{t("settings.sourceControl.loginHint")}</Txt>
          </If>
          <If when={!props.github.cli.installed}>
            <Txt size="small" tone="3">{t("settings.sourceControl.installGh")}</Txt>
          </If>
        </SettingBlock>
        <If when={props.github.appSignIn}>
          <GitHubAppSignIn envId={props.envId} signedIn={props.github.appSession} account={props.github.account} onChanged={props.onChanged} />
        </If>
      </SettingDisclosure>
    </Target>
  );
}

function MachineSourceControl(props: { envId: string }) {
  const online = () => isOnline(props.envId);
  const scan = resource(online, (ready) => ready ? discoverSourceControl(props.envId) : undefined);
  const result = () => online() && !scan()?.error ? scan() : undefined;
  const loading = () => online() && scan.loading() && !scan();
  return (
    <>
      <SettingGroup
        label={t("settings.sourceControl.versionControl")}
        trailing={<Button variant="outline" icon="refresh" label={t("settings.sourceControl.scan")}
          testID="settings-source-control-scan" accessibilityLabel={t("settings.sourceControl.rescan")}
          disabled={!online() || scan.loading()} busy={scan.loading()} onPress={() => scan.refetch()} />}
      >
        <If when={!online()}><SettingRow title={t("settings.sourceControl.offline")} /></If>
        <If when={loading()}>
          <View testID="settings-source-control-loading" accessibilityLabel={t("settings.sourceControl.scanning")}>
            <DiscoverySkeleton />
          </View>
        </If>
        <If when={online() && scan()?.error}>
          <SettingRow title={t("settings.sourceControl.scanFailed")} />
        </If>
        <If when={result()?.git}>{(git) =>
          <Row entry={gitEntry} testID="settings-source-control-git" leading={<Icon name="branch" tone="3" />}
            description={git().installed ? toolVersion(git()) : t("settings.sourceControl.installGit")}>
            <ToolStatus available={git().installed}
              label={git().installed ? t("settings.sourceControl.installed") : t("settings.sourceControl.missing")} />
          </Row>
        }</If>
      </SettingGroup>
      <If when={loading() || result()?.github}>
        <SettingGroup label={t("settings.sourceControl.providers")}>
          <If when={result()?.github} else={<DiscoverySkeleton />}>{(github) =>
            <GitHubRow envId={props.envId} github={github()} onChanged={() => scan.refetch()} />
          }</If>
        </SettingGroup>
      </If>
      <RepositoryDefaults />
      <GitFetchInterval />
      <CommitWriting />
    </>
  );
}

export function SourceControlPage() {
  return (
    <View testID="settings-page-source-control">
      <SettingsHeader
        title={t("settings.page.sourceControl")}
        titleTrailing={<Target entry={repositoryScope} shrink><SettingsScope projectTestID="setting-repository-scope" /></Target>}
      />
      <If when={settingsProjectId() === null}>
        <Each of={[settingsTarget()]} key={(id) => id}>
          {(envId) => <MachineSourceControl envId={envId()} />}
        </Each>
      </If>
      <If when={settingsProjectId() !== null}>
        <If when={settingsProject()} else={<SettingGroup><SettingRow title={t("settings.scope.unavailable")} /></SettingGroup>}>
          <RepositoryDefaults />
        </If>
      </If>
    </View>
  );
}
