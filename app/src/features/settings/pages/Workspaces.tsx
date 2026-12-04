import { showWorktreeSettingsFirst } from "../../shell/state";
import { View } from "nsh";
import { t } from "nsh/i18n";
import { agents, saveWorktreeLaunch, saveWorktreesDirectory, setProjectAgent, settings, source, workspaces, type ProjectView } from "../../../store/client";
import { Button } from "../../../ui/Button";
import { Icon } from "../../../ui/Icon";
import { Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../../ui/Menu";
import { Select } from "../../../ui/Select";
import { SettingGroup, SettingRow, SettingsHeader } from "../../../ui/Setting";
import { Switch } from "../../../ui/Switch";
import { TextField } from "../../../ui/TextField";
import { pickProject } from "../../newthread/actions";
import { persist, reportAsync, reveal } from "../../shell/feedback";
import { failureText } from "../../shell/failures";
import { shortPath } from "../../shell/names";
import { InlineInput } from "../../../ui/InlineInput";
import { isRenaming, startRename } from "../../shell/state";
import { finishWorkspaceRename, removeWorkspace } from "../../sidebar/actions";
import { WorktreeManagement } from "./WorktreeManagement";

function WorkspaceRow(props: { project: ProjectView }) {
  const live = () => source() === "live";
  const fallbackAgent = () => agents().find((agent) => agent.agentId === settings().defaultAgentId)?.name ?? "";
  return (
    <SettingRow
      title={props.project.name}
      description={shortPath(props.project.workspaceRoot)}
      clamp
      editor={
        isRenaming(props.project.projectId, "settings") ? (
          <InlineInput
            testID={`workspace-${props.project.projectId}-rename`}
            value={props.project.name}
            label={t("settings.workspace.rename")}
            onDone={(value) => finishWorkspaceRename(props.project, value)}
          />
        ) : undefined
      }
      testID={`workspace-${props.project.projectId}`}
      leading={<Icon name="folder" size={16} tone="3" />}
    >
      <Select
        testID={`workspace-${props.project.projectId}-agent`}
        label={t("settings.workspace.agent")}
        value={props.project.defaultAgentId ?? ""}
        disabled={!live()}
        options={[
          { value: "", label: fallbackAgent() ? t("settings.workspace.agentDefaultNamed", { agent: fallbackAgent() }) : t("settings.workspace.agentDefault") },
          ...agents()
            .filter((agent) => agent.enabled)
            .map((agent) => ({ value: agent.agentId, label: agent.name })),
        ]}
        onChange={(value) => persist(setProjectAgent(props.project, value))}
      />
      <Menu
        label={t("settings.workspace.more")}
        align="end"
        width="narrow"
        trigger={<MenuIconTrigger icon="more" size={26} iconSize={16} />}
        testID={`workspace-${props.project.projectId}-more`}
      >
        <MenuItem label={t("settings.workspace.rename")} disabled={!live()} onSelect={() => startRename(props.project.projectId, "settings")} />
        <MenuItem label={t("settings.workspace.reveal")} onSelect={() => reveal(props.project.workspaceRoot)} />
        <MenuSeparator />
        <MenuItem
          label={t("settings.workspace.remove")}
          disabled={!live()}
          onSelect={() => void removeWorkspace(props.project)}
          testID={`workspace-${props.project.projectId}-remove`}
        />
      </Menu>
    </SettingRow>
  );
}

function WorktreeLocation() {
  const live = () => source() === "live";
  const save = (value: string) => {
    if (!live()) return;
    reportAsync(saveWorktreesDirectory(value), (code) =>
      code === "invalidParams" ? t("settings.worktree.invalidLocation") : failureText(code),
    );
  };
  return (
    <SettingGroup>
      <SettingRow title={t("settings.worktree.location")} description={t("settings.worktree.locationHint")}>
        <TextField
          testID="worktrees-location"
          label={t("settings.worktree.location")}
          placeholder={t("settings.worktree.defaultLocation")}
          value={settings().worktreesDirectory}
          width="small"
          mono
          disabled={!live()}
          onCommit={save}
        />
        <If when={settings().worktreesDirectory !== ""}>
          <Button
            label={t("settings.worktree.reset")}
            accessibilityLabel={t("settings.worktree.resetLocation")}
            testID="worktrees-location-reset"
            disabled={!live()}
            onPress={() => save("")}
          />
        </If>
      </SettingRow>
      <SettingRow title={t("new.worktree.startFromOrigin")}>
        <Switch
          testID="setting-worktrees-start-from-origin"
          label={t("settings.worktree.startFromRemoteDefault")}
          checked={settings().newWorktreesStartFromOrigin}
          disabled={!live()}
          onChange={(startFromOrigin) => persist(saveWorktreeLaunch({ startFromOrigin }))}
        />
      </SettingRow>
    </SettingGroup>
  );
}

export function WorkspacesPage() {
  return (
    <View testID="settings-page-workspaces">
      <SettingsHeader title={t("settings.page.workspaces")} description={t("settings.workspacesHint")} />
      <If when={showWorktreeSettingsFirst()}><WorktreeManagement /></If>
      <SettingGroup
        trailing={
          <Button variant="outline" icon="plus" label={t("settings.workspace.add")} disabled={source() !== "live"} onPress={pickProject} testID="workspace-add" />
        }
      >
        <If when={workspaces().length > 0} else={<SettingRow title={t("settings.workspace.none")} description={t("settings.workspace.noneHint")} />}>
          <Each of={workspaces()} key={(project) => project.projectId}>
            {(project) => <WorkspaceRow project={project()} />}
          </Each>
        </If>
      </SettingGroup>
      <WorktreeLocation />
      <If when={!showWorktreeSettingsFirst()}><WorktreeManagement /></If>
    </View>
  );
}
