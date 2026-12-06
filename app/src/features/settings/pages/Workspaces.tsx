import { showWorktreeSettingsFirst } from "../../../shared/dialogs";
import { isRenaming, startRename } from "../../../shared/rename";
import { View } from "nsh";
import { t } from "nsh/i18n";
import { Row, settingText, Target } from "../rows";
import { agents, settings, source, workspaces } from "../../../store/session";
import { saveWorktreeLaunch, saveWorktreesDirectory } from "../../../store/settings";
import { setProjectAgent } from "../../../store/threads";
import type { ProjectView } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { Icon } from "../../../ui/Icon";
import { Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../../ui/Menu";
import { Select } from "../../../ui/Select";
import { SettingGroup, SettingRow, SettingsHeader } from "../../../ui/Setting";
import { Switch } from "../../../ui/Switch";
import { TextField } from "../../../ui/TextField";
import { pickProject } from "../../newthread/actions";
import { saveSetting } from "../save";
import { reportAsync, reveal } from "../../../shared/feedback";
import { failureText } from "../../../shared/failures";
import { shortPath } from "../../../shared/names";
import { InlineInput } from "../../../ui/InlineInput";
import { finishWorkspaceRename, removeWorkspace } from "../../sidebar/actions";
import { WorktreeManagement, worktreeRows } from "./WorktreeManagement";

const addWorkspace = settingText("settings.workspace.add");
const workspaceEntry = (project: ProjectView) => settingText("settings.workspace.agent", {
  scope: project.projectId,
  context: project.name,
  aliases: ["settings.workspace.rename", "settings.workspace.reveal", "settings.workspace.remove"],
  keywords: [project.name],
});

const location = settingText("settings.worktree.location", { aliases: ["settings.worktree.resetLocation"] });
const startFromOrigin = settingText("new.worktree.startFromOrigin", { aliases: ["settings.worktree.startFromRemoteDefault"] });

export const workspacesRows = () => [addWorkspace, ...workspaces().map(workspaceEntry), location, startFromOrigin, ...worktreeRows()];

function WorkspaceRow(props: { project: ProjectView }) {
  const live = () => source() === "live";
  const fallbackAgent = () => agents().find((agent) => agent.agentId === settings().defaultAgentId)?.name ?? "";
  return (
    <Row
      entry={workspaceEntry(props.project)}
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
        onChange={(value) => saveSetting(setProjectAgent(props.project, value))}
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
    </Row>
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
      <Row entry={location} description={t("settings.worktree.locationHint")}>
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
      </Row>
      <Row entry={startFromOrigin}>
        <Switch
          testID="setting-worktrees-start-from-origin"
          label={t("settings.worktree.startFromRemoteDefault")}
          checked={settings().newWorktreesStartFromOrigin}
          disabled={!live()}
          onChange={(checked) => saveSetting(saveWorktreeLaunch({ startFromOrigin: checked }))}
        />
      </Row>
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
          <Target entry={addWorkspace}>
            <Button variant="outline" icon="plus" label={addWorkspace.label()} disabled={source() !== "live"} onPress={pickProject} testID="workspace-add" />
          </Target>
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
