import { resource, View } from "nsh";
import { t } from "nsh/i18n";
import { discoverSourceControl } from "../../../store/settings";
import { localOnline, settings } from "../../../store/session";
import type { SourceControlAuthStatus, SourceControlGitHubView, SourceControlToolView } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { SettingGroup, SettingRow, SettingsHeader } from "../../../ui/Setting";
import { Txt } from "../../../ui/Txt";
import { Row, settingText } from "../rows";
import { CommitWriting, commitWritingRows } from "./CommitWriting";
import { GitHubAppSignIn, githubAppEntry } from "./GitHubAppSignIn";

const gitEntry = settingText("settings.sourceControl.git");
const githubEntry = settingText("settings.sourceControl.github");

export const sourceControlRows = () => [gitEntry, githubEntry, ...(settings().githubAppConfigured ? [githubAppEntry] : []), ...commitWritingRows()];

const authLabels: Record<SourceControlAuthStatus, () => string> = {
  authenticated: () => t("settings.sourceControl.signedIn"),
  unauthenticated: () => t("settings.sourceControl.signedOut"),
  unknown: () => t("settings.sourceControl.authUnknown"),
};

function installStatus(tool: SourceControlToolView) {
  return tool.installed ? t("settings.sourceControl.installed") : t("settings.sourceControl.missing");
}

function version(tool: SourceControlToolView) {
  return tool.version ? t("settings.sourceControl.version", { version: tool.version }) : undefined;
}

function githubAccount(github: SourceControlGitHubView) {
  if (github.account && github.host) {
    return t("settings.sourceControl.accountOnHost", { account: github.account, host: github.host });
  }
  return github.account ?? authLabels[github.auth]();
}

export function SourceControlPage() {
  const scan = resource(localOnline, discoverSourceControl);
  const result = () => localOnline() && !scan()?.error ? scan() : undefined;
  return (
    <View testID="settings-page-source-control">
      <SettingsHeader title={t("settings.page.sourceControl")} />
      <SettingGroup
        label={t("settings.sourceControl.versionControl")}
        trailing={
          <Button
            icon="refresh"
            label={t("settings.sourceControl.scan")}
            testID="settings-source-control-scan"
            accessibilityLabel={t("settings.sourceControl.rescan")}
            disabled={!localOnline() || scan.loading()}
            busy={scan.loading()}
            onPress={() => scan.refetch()}
          />
        }
      >
        <If when={!localOnline()}><SettingRow title={t("settings.sourceControl.offline")} /></If>
        <If when={localOnline() && scan.loading() && !scan()}>
          <SettingRow title={t("settings.sourceControl.scanning")} />
        </If>
        <If when={localOnline() && scan()?.error}>
          <SettingRow title={t("settings.sourceControl.scanFailed")} />
        </If>
        <If when={result()?.git}>{(git) =>
          <Row
            entry={gitEntry}
            testID="settings-source-control-git"
            description={git().installed ? version(git()) : t("settings.sourceControl.installGit")}
          >
            <Txt size="small" tone="3">{installStatus(git())}</Txt>
          </Row>
        }</If>
      </SettingGroup>
      <If when={result()?.github}>{(github) =>
        <SettingGroup label={t("settings.sourceControl.providers")}>
          <Row
            entry={githubEntry}
            testID="settings-source-control-github"
            description={github().cli.installed ? version(github().cli) : t("settings.sourceControl.installGh")}
            detail={
              <View class="gap-0.5">
                <Txt size="small" tone="3">{githubAccount(github())}</Txt>
                <If when={github().environmentVariable}>{(variable) =>
                  <Txt size="small" tone="3">{t("settings.sourceControl.environmentToken", { variable: variable() })}</Txt>
                }</If>
                <If when={github().cli.installed && github().auth === "unauthenticated"}>
                  <Txt size="small" tone="3">{t("settings.sourceControl.loginHint")}</Txt>
                </If>
              </View>
            }
          >
            <Txt size="small" tone="3">{installStatus(github().cli)}</Txt>
          </Row>
          <If when={github().appSignIn}>
            <GitHubAppSignIn signedIn={github().appSession} account={github().account} onChanged={() => scan.refetch()} />
          </If>
        </SettingGroup>
      }</If>
      <CommitWriting />
    </View>
  );
}
