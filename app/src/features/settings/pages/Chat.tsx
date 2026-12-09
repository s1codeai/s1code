import { platform, View } from "nsh";
import { t } from "nsh/i18n";
import { Row, SelectRow, settingText } from "../rows";
import { agents, settings, isLive } from "../../../store/session";
import { saveChatDefaults, saveWorktreeLaunch } from "../../../store/settings";
import { Segmented } from "../../../ui/Segmented";
import { SettingGroup, SettingsHeader } from "../../../ui/Setting";
import { permissionHint, permissionLabel } from "../../composer/Composer";
import { supportedMode } from "../../composer/permission";
import { persist } from "../../../shared/feedback";
import { sendShortcuts } from "../../../shared/shortcuts";
import { keyParts } from "../../../ui/keys";
import { defaultPrefs, prefs, setPref } from "../prefs";

const rows = {
  defaultAgent: settingText("settings.defaultAgent"),
  defaultPermission: settingText("settings.defaultPermission"),
  defaultWorkspace: settingText("settings.worktree.defaultWorkspace", { aliases: ["new.worktree.current", "new.worktree.new"] }),
  sendKey: settingText("settings.sendKey"),
  followUp: settingText("settings.followUp"),
};

export const chatRows = () => Object.values(rows);

export function ChatPage() {
  const enabled = () => agents().filter((agent) => agent.enabled);
  const defaultAgent = () => settings().defaultAgentId || enabled()[0]?.agentId || "";
  const modes = () => enabled().find((agent) => agent.agentId === defaultAgent())?.capabilities.permissionModes ?? [];
  return (
    <View testID="settings-page-chat">
      <SettingsHeader title={t("settings.page.chat")} />
      <SettingGroup label={t("settings.group.newChats")}>
        <SelectRow
          entry={rows.defaultAgent}
          testID="setting-default-agent"
          disabled={!isLive()}
          value={defaultAgent()}
          options={enabled().map((agent) => ({ value: agent.agentId, label: agent.name }))}
          save={(value) => saveChatDefaults({ agentId: value })}
        />
        <SelectRow
          entry={rows.defaultPermission}
          description={t("settings.defaultPermissionHint")}
          testID="setting-default-permission"
          disabled={!isLive()}
          value={supportedMode(modes(), settings().defaultPermission)}
          options={modes().map((mode) => ({
            value: mode,
            label: permissionLabel(mode),
            description: permissionHint(mode),
          }))}
          save={(value) => saveChatDefaults({ permission: value })}
        />
        <SelectRow<"local" | "worktree">
          entry={rows.defaultWorkspace}
          description={t("settings.worktree.defaultWorkspaceHint")}
          testID="setting-default-workspace"
          value={settings().defaultToWorktree ? "worktree" : "local"}
          options={[
            { value: "local", label: t("new.worktree.current") },
            { value: "worktree", label: t("new.worktree.new") },
          ]}
          disabled={!isLive()}
          save={(mode) => saveWorktreeLaunch({ mode })}
        />
      </SettingGroup>
      <SettingGroup label={t("settings.group.composer")}>
        <Row
          entry={rows.sendKey}
          reset={{ visible: prefs().sendKey !== defaultPrefs.sendKey, save: () => setPref("sendKey", defaultPrefs.sendKey) }}
          description={t("settings.sendKeyHint")}
        >
          <Segmented
            testID="setting-send-key"
            label={t("settings.sendKey")}
            value={prefs().sendKey}
            options={[
              { value: "enter", label: t("settings.sendEnter"), testID: "send-enter" },
              { value: "mod-enter", label: platform.os === "windows" ? keyParts(sendShortcuts["mod-enter"]).join("+") : t("settings.sendModEnter"), testID: "send-mod-enter" },
            ]}
            onChange={(value) => persist(setPref("sendKey", value))}
          />
        </Row>
        <SelectRow
          entry={rows.followUp}
          reset={{
            visible: settings().followUp !== settings().defaultFollowUp,
            disabled: !isLive(),
            save: () => saveChatDefaults({ followUp: settings().defaultFollowUp }),
          }}
          description={t("settings.followUpHint")}
          testID="setting-follow-up"
          disabled={!isLive()}
          value={settings().followUp}
          options={[
            { value: "queue", label: t("settings.followQueue"), description: t("settings.followQueueHint") },
            { value: "steer", label: t("settings.followSteer"), description: t("settings.followSteerHint") },
          ]}
          save={(value) => saveChatDefaults({ followUp: value })}
        />
      </SettingGroup>
    </View>
  );
}
