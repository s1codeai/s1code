import { platform, View } from "nsh";
import { t } from "nsh/i18n";
import { desktopText } from "../../../i18n/locale";
import { Row, settingText, SwitchRow, Target } from "../rows";
import { saveMaintenance } from "../../../store/settings";
import { LOCAL, localEnvironment, remoteEnvironments, settings, isLive, localOnline } from "../../../store/session";
import { Button } from "../../../ui/Button";
import { Glyph, type GlyphKind } from "../../../ui/Glyph";
import { Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../../ui/Menu";
import { Txt } from "../../../ui/Txt";
import { currentDaemonInfo, restartingDaemon, restartLocalDaemon } from "../daemon";
import { needsReconnect } from "../../../shared/connection";
import { failureText } from "../../../shared/failures";
import { ConnectCard } from "../../environments/Account";
import { openPairDialog } from "../../environments/actions";
import { useCloudEnvironments } from "../../environments/CloudRows";
import { MachineMenuItems } from "../../environments/EnvironmentDetails";
import { EnvironmentsSection, remoteEntry } from "../../environments/EnvironmentsSection";
import { LocalConnectionIssue, LocalEnvironmentGroup, localEnvironmentAvailable, localEnvironmentEntry } from "../../environments/LocalEnvironment";
import { MachineUpdateButton, UpdateSubtitle } from "../../updates/SettingsUpdates";
import { useRelayAvailability } from "../../environments/map/relayAvailability";

const rows = {
  restart: settingText("settings.env.restart", { aliases: [platform.os === "windows" ? "env.thisPC" : "settings.env.thisMac"] }),
  keepAwake: settingText("settings.env.keepAwake"),
  addRemote: settingText("remote.add", { aliases: ["settings.group.remote", "remote.pair.title"], keywords: ["pair", "tailscale", "remote", "s1 connect"] }),
};

export const environmentRows = () => [
  ...(localEnvironmentAvailable() ? [localEnvironmentEntry] : []),
  ...(localEnvironment() ? [rows.restart, rows.keepAwake] : []),
  rows.addRemote,
  ...remoteEnvironments().map(remoteEntry),
];

function LocalDetails() {
  const connectionGlyph = (): GlyphKind => {
    if (restartingDaemon() || localEnvironment()?.connection === "connecting") return "spin";
    return localOnline() ? "success" : "destructive";
  };
  const connectionLine = () => {
    if (restartingDaemon()) return t("settings.env.restarting");
    return localOnline() ? t("settings.env.online") : t("settings.env.offline");
  };
  const restartUnavailable = () => currentDaemonInfo()?.restartUnavailable;
  return (
    <>
      <Row
        entry={rows.restart}
        body={needsReconnect(localEnvironment()) ? <LocalConnectionIssue /> : undefined}
        title={desktopText("settings.env.thisMac")}
        detail={
          <View class="h-[18px] min-w-0 flex-row items-center gap-1">
            <Glyph kind={connectionGlyph()} />
            <Txt size="small" tone="3" lines={1} testID="env-status">{connectionLine()}</Txt>
            <UpdateSubtitle envId={LOCAL} version />
          </View>
        }
      >
        <MachineUpdateButton envId={LOCAL} />
        <Menu label={t("remote.more")} align="end" width="narrow"
          trigger={<MenuIconTrigger icon="more" size={26} iconSize={14} label={t("remote.more")} testID="env-local-menu" />}>
          <MenuItem
            icon="refresh"
            label={t("settings.env.restart")}
            disabled={!isLive() || !localOnline() || restartingDaemon() || Boolean(restartUnavailable())}
            description={restartUnavailable() ? failureText(restartUnavailable()) : undefined}
            onSelect={restartLocalDaemon}
            testID="env-restart"
          />
          <If when={localEnvironment()}>
            {(env) => (
              <>
                <MenuSeparator />
                <MachineMenuItems env={env()} />
              </>
            )}
          </If>
        </Menu>
      </Row>
      <SwitchRow
        entry={rows.keepAwake}
        description={t("settings.env.keepAwakeHint")}
        testID="setting-keep-awake"
        checked={settings().keepAwake}
        disabled={!localOnline()}
        save={(checked) => saveMaintenance({ keepAwake: checked }, LOCAL)}
      />
    </>
  );
}

export function EnvironmentPage() {
  const cloud = useCloudEnvironments();
  const relayAvailability = useRelayAvailability(cloud.loaded, cloud.notAdded);
  return (
    <View testID="settings-page-environment">
      <EnvironmentsSection
        local={localEnvironment()}
        remote={remoteEnvironments()}
        cloud={cloud.notAdded()}
        relayAvailability={relayAvailability()}
        localDetails={() => <LocalDetails />}
        account={<ConnectCard list={cloud.loaded()} />}
        thisApp={<LocalEnvironmentGroup />}
        onAdd={cloud.settled() ? openPairDialog : undefined}
        add={
          <Target entry={rows.addRemote}>
            <Button variant="outline" icon="plus" label={rows.addRemote.label()} onPress={openPairDialog} testID="env-remote-add" />
          </Target>
        }
      />
    </View>
  );
}
