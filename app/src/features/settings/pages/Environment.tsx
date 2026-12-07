import { View } from "nsh";
import { t } from "nsh/i18n";
import { Row, settingText, SwitchRow, type SettingEntry } from "../rows";
import { formatDuration } from "../../../i18n/format";
import { saveGitFetchInterval, saveMaintenance } from "../../../store/settings";
import { localEnvironment, settings, isLive, localOnline } from "../../../store/session";
import type { DaemonInfoView } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { Glyph, type GlyphKind } from "../../../ui/Glyph";
import { IconButton } from "../../../ui/IconButton";
import { SettingBlock, SettingCard, SettingGroup, SettingsHeader } from "../../../ui/Setting";
import { TextField } from "../../../ui/TextField";
import { showToast } from "../../../ui/Toast";
import { Txt } from "../../../ui/Txt";
import { currentDaemonInfo, restartingDaemon, restartLocalDaemon } from "../daemon";
import { copyText, reveal, saveSetting } from "../../../shared/feedback";
import { shortPath } from "../../../shared/names";
import { failureText } from "../../../shared/failures";

const rows = {
  restart: settingText("settings.env.restart", { aliases: ["settings.env.thisMac"] }),
  dataDir: settingText("settings.env.dataDir", { aliases: ["settings.group.paths"] }),
  file: settingText("settings.env.settingsFile"),
  database: settingText("settings.env.database"),
  logs: settingText("settings.env.logs"),
  socket: settingText("settings.env.socket"),
  shell: settingText("settings.env.path", { aliases: ["settings.group.shell"] }),
  keepAwake: settingText("settings.env.keepAwake"),
};

export const environmentRows = () => {
  const daemon = currentDaemonInfo();
  return [
    rows.restart,
    ...(daemon ? [
      rows.dataDir,
      rows.database,
      rows.socket,
      ...(daemon.settingsPath ? [rows.file] : []),
      ...(daemon.logPath ? [rows.logs] : []),
      ...(daemon.shellPath ? [rows.shell] : []),
    ] : []),
    rows.keepAwake,
    gitFetchIntervalEntry,
  ];
};

export const gitFetchIntervalEntry = settingText("settings.gitFetchInterval", {
  aliases: ["settings.backgroundActivity"],
});

function GitFetchInterval() {
  const save = (value: string) => {
    const seconds = Number(value.trim());
    if (!value.trim() || !Number.isInteger(seconds) || seconds < 0 || seconds > 4_294_967_295) {
      showToast(() => t("failure.invalidSetting"));
      return;
    }
    saveSetting(saveGitFetchInterval(seconds));
  };
  return (
    <SettingGroup label={t("settings.backgroundActivity")}>
      <Row entry={gitFetchIntervalEntry} description={t("settings.gitFetchHint")}>
        <TextField
          testID="setting-git-fetch-interval"
          label={t("settings.gitFetchSeconds")}
          value={String(settings().automaticGitFetchSeconds)}
          placeholder=""
          width="small"
          disabled={!localOnline()}
          onCommit={save}
        />
        <Txt size="small" tone="3">{t("settings.gitFetchUnit")}</Txt>
      </Row>
    </SettingGroup>
  );
}

function PathRow(props: { entry: SettingEntry; path: string; testID?: string; reveal?: boolean }) {
  return (
    <Row entry={props.entry} testID={props.testID}>
      <View class="max-w-[300px] shrink">
        <Txt size="code" tone="2" lines={1} shrink>
          {shortPath(props.path)}
        </Txt>
      </View>
      <IconButton icon="copy" size={26} iconSize={14} label={t("settings.env.copy")} onPress={() => copyText(props.path)} />
      <If when={props.reveal !== false}>
        <IconButton icon="external" size={26} iconSize={14} label={t("settings.env.reveal")} onPress={() => reveal(props.path)} />
      </If>
    </Row>
  );
}

function statusLine(daemon: DaemonInfoView): string {
  return t("settings.env.statusLine", {
    version: daemon.daemonVersion,
    pid: daemon.pid,
    uptime: formatDuration(Date.now() - daemon.startedAt),
  });
}

export function EnvironmentPage() {
  const connectionGlyph = (): GlyphKind => {
    if (localOnline()) return "success";
    return localEnvironment()?.connection === "connecting" ? "spin" : "destructive";
  };
  const connectionLine = () => {
    const state = localOnline() ? t("settings.env.online") : t("settings.env.offline");
    const daemon = currentDaemonInfo();
    return daemon ? t("settings.env.onlineLine", { state, detail: statusLine(daemon) }) : state;
  };
  const restartUnavailable = () => currentDaemonInfo()?.restartUnavailable;
  return (
    <View testID="settings-page-environment">
      <SettingsHeader title={t("settings.page.environment")} description={t("settings.environmentHint")} />
      <View class="pt-6">
        <SettingCard>
          <Row
            entry={rows.restart}
            title={t("settings.env.thisMac")}
            effect={restartUnavailable() ? failureText(restartUnavailable()) : undefined}
            detail={
              <View class="flex-row items-center gap-1.5">
                <Glyph kind={connectionGlyph()} />
                <Txt size="small" tone="3" lines={1} shrink testID="env-status">
                  {connectionLine()}
                </Txt>
              </View>
            }
          >
            <Button
              variant="outline"
              icon="refresh"
              label={t("settings.env.restart")}
              disabled={!isLive() || restartingDaemon() || Boolean(restartUnavailable())}
              busy={restartingDaemon()}
              onPress={restartLocalDaemon}
              testID="env-restart"
            />
          </Row>
        </SettingCard>
      </View>
      <GitFetchInterval />
      <If when={currentDaemonInfo()}>
        {(daemon) => (
          <>
            <SettingGroup label={t("settings.group.paths")}>
              <PathRow entry={rows.dataDir} path={daemon().home} testID="env-path-home" />
              <If when={daemon().settingsPath}>
                <PathRow entry={rows.file} path={daemon().settingsPath} />
              </If>
              <PathRow entry={rows.database} path={daemon().databasePath} />
              <If when={daemon().logPath}>
                <PathRow entry={rows.logs} path={daemon().logPath} />
              </If>
              <PathRow entry={rows.socket} path={daemon().socket} reveal={false} />
            </SettingGroup>
            <If when={daemon().shellPath}>
              <SettingGroup label={t("settings.group.shell")}>
                <Row entry={rows.shell} description={t("settings.env.shellPathHint")}>
                  <IconButton icon="copy" size={26} iconSize={14} label={t("settings.env.copy")} onPress={() => copyText(daemon().shellPath)} />
                </Row>
                <SettingBlock>
                  <Txt size="code" tone="2">
                    {daemon().shellPath.split(":").join(":​")}
                  </Txt>
                </SettingBlock>
              </SettingGroup>
            </If>
          </>
        )}
      </If>
      <SettingGroup label={t("settings.group.power")}>
        <SwitchRow
          entry={rows.keepAwake}
          description={t("settings.env.keepAwakeHint")}
          testID="setting-keep-awake"
          checked={settings().keepAwake}
          disabled={!isLive()}
          save={(checked) => saveMaintenance({ keepAwake: checked })}
        />
      </SettingGroup>
    </View>
  );
}
