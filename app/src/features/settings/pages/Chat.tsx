import { View } from "nsh";
import { t } from "nsh/i18n";
import { agents, saveChatDefaults, saveWorktreeLaunch, settings, source } from "../../../store/client";
import { Segmented } from "../../../ui/Segmented";
import { Select } from "../../../ui/Select";
import { SettingGroup, SettingRow, SettingsHeader } from "../../../ui/Setting";
import { permissionHint, permissionLabel } from "../../composer/Composer";
import { supportedMode } from "../../composer/permission";
import { persist } from "../../shell/feedback";
import { prefs, setPref, type SendKey } from "../prefs";

export function ChatPage() {
  const enabled = () => agents().filter((agent) => agent.enabled);
  const defaultAgent = () => settings().defaultAgentId || enabled()[0]?.agentId || "";
  const modes = () => enabled().find((agent) => agent.agentId === defaultAgent())?.capabilities.permissionModes ?? [];
  return (
    <View testID="settings-page-chat">
      <SettingsHeader title={t("settings.page.chat")} />
      <SettingGroup label={t("settings.group.newChats")}>
        <SettingRow title={t("settings.defaultAgent")} description={t("settings.defaultAgentHint")}>
          <Select
            testID="setting-default-agent"
            label={t("settings.defaultAgent")}
            value={defaultAgent()}
            options={enabled().map((agent) => ({ value: agent.agentId, label: agent.name }))}
            onChange={(value) => persist(saveChatDefaults({ agentId: value }))}
          />
        </SettingRow>
        <SettingRow title={t("settings.defaultPermission")} description={t("settings.defaultPermissionHint")}>
          <Select
            testID="setting-default-permission"
            label={t("settings.defaultPermission")}
            value={supportedMode(modes(), settings().defaultPermission)}
            options={modes().map((mode) => ({
              value: mode,
              label: permissionLabel(mode),
              description: permissionHint(mode),
            }))}
            onChange={(value) => persist(saveChatDefaults({ permission: value }))}
          />
        </SettingRow>
      </SettingGroup>
      <SettingGroup>
        <SettingRow title={t("settings.worktree.defaultWorkspace")} description={t("settings.worktree.defaultWorkspaceHint")}>
          <Select<"local" | "worktree">
            testID="setting-default-workspace"
            label={t("settings.worktree.defaultWorkspace")}
            value={settings().defaultToWorktree ? "worktree" : "local"}
            options={[
              { value: "local", label: t("new.worktree.current") },
              { value: "worktree", label: t("new.worktree.new") },
            ]}
            disabled={source() !== "live"}
            onChange={(mode) => persist(saveWorktreeLaunch({ mode }))}
          />
        </SettingRow>
      </SettingGroup>
      <SettingGroup label={t("settings.group.composer")}>
        <SettingRow title={t("settings.sendKey")} description={t("settings.sendKeyHint")}>
          <Segmented
            testID="setting-send-key"
            label={t("settings.sendKey")}
            value={prefs().sendKey}
            options={[
              { value: "enter", label: t("settings.sendEnter"), testID: "send-enter" },
              { value: "mod-enter", label: t("settings.sendModEnter"), testID: "send-mod-enter" },
            ]}
            onChange={(value) => setPref("sendKey", value as SendKey)}
          />
        </SettingRow>
        <SettingRow title={t("settings.followUp")} description={t("settings.followUpHint")}>
          <Select
            testID="setting-follow-up"
            label={t("settings.followUp")}
            value={settings().followUp}
            options={[
              { value: "queue", label: t("settings.followQueue"), description: t("settings.followQueueHint") },
              { value: "steer", label: t("settings.followSteer"), description: t("settings.followSteerHint") },
            ]}
            onChange={(value) => persist(saveChatDefaults({ followUp: value }))}
          />
        </SettingRow>
      </SettingGroup>
    </View>
  );
}
