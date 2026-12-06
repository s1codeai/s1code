import { View } from "nsh";
import { t } from "nsh/i18n";
import { Row, settingText } from "../rows";
import { agents, settings, source } from "../../../store/session";
import { saveChatDefaults, saveWorktreeLaunch } from "../../../store/settings";
import { Segmented } from "../../../ui/Segmented";
import { Select } from "../../../ui/Select";
import { SettingGroup, SettingsHeader } from "../../../ui/Setting";
import { permissionHint, permissionLabel } from "../../composer/Composer";
import { supportedMode } from "../../composer/permission";
import { saveSetting } from "../save";
import { defaultPrefs, prefs, setPref, type SendKey } from "../prefs";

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
        <Row entry={rows.defaultAgent}>
          <Select
            testID="setting-default-agent"
            disabled={source() !== "live"}
            label={t("settings.defaultAgent")}
            value={defaultAgent()}
            options={enabled().map((agent) => ({ value: agent.agentId, label: agent.name }))}
            onChange={(value) => saveSetting(saveChatDefaults({ agentId: value }))}
          />
        </Row>
        <Row entry={rows.defaultPermission} description={t("settings.defaultPermissionHint")}>
          <Select
            testID="setting-default-permission"
            disabled={source() !== "live"}
            label={t("settings.defaultPermission")}
            value={supportedMode(modes(), settings().defaultPermission)}
            options={modes().map((mode) => ({
              value: mode,
              label: permissionLabel(mode),
              description: permissionHint(mode),
            }))}
            onChange={(value) => saveSetting(saveChatDefaults({ permission: value }))}
          />
        </Row>
      </SettingGroup>
      <SettingGroup>
        <Row entry={rows.defaultWorkspace} description={t("settings.worktree.defaultWorkspaceHint")}>
          <Select<"local" | "worktree">
            testID="setting-default-workspace"
            label={t("settings.worktree.defaultWorkspace")}
            value={settings().defaultToWorktree ? "worktree" : "local"}
            options={[
              { value: "local", label: t("new.worktree.current") },
              { value: "worktree", label: t("new.worktree.new") },
            ]}
            disabled={source() !== "live"}
            onChange={(mode) => saveSetting(saveWorktreeLaunch({ mode }))}
          />
        </Row>
      </SettingGroup>
      <SettingGroup label={t("settings.group.composer")}>
        <Row
          entry={rows.sendKey}
          reset={{ visible: prefs().sendKey !== defaultPrefs.sendKey, action: () => saveSetting(setPref("sendKey", defaultPrefs.sendKey)) }}
          description={t("settings.sendKeyHint")}
        >
          <Segmented
            testID="setting-send-key"
            label={t("settings.sendKey")}
            value={prefs().sendKey}
            options={[
              { value: "enter", label: t("settings.sendEnter"), testID: "send-enter" },
              { value: "mod-enter", label: t("settings.sendModEnter"), testID: "send-mod-enter" },
            ]}
            onChange={(value) => saveSetting(setPref("sendKey", value as SendKey))}
          />
        </Row>
        <Row
          entry={rows.followUp}
          effect={t("settings.effect.nextMessage")}
          reset={{
            visible: settings().followUp !== settings().defaultFollowUp,
            disabled: source() !== "live",
            action: () => saveSetting(saveChatDefaults({ followUp: settings().defaultFollowUp })),
          }}
          description={t("settings.followUpHint")}
        >
          <Select
            testID="setting-follow-up"
            disabled={source() !== "live"}
            label={t("settings.followUp")}
            value={settings().followUp}
            options={[
              { value: "queue", label: t("settings.followQueue"), description: t("settings.followQueueHint") },
              { value: "steer", label: t("settings.followSteer"), description: t("settings.followSteerHint") },
            ]}
            onChange={(value) => saveSetting(saveChatDefaults({ followUp: value }))}
          />
        </Row>
      </SettingGroup>
    </View>
  );
}
