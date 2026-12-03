import { View } from "nsh";
import { t } from "nsh/i18n";
import { agents, setProjectAgent, settings, source, workspaces, type ProjectView } from "../../../store/client";
import { Button } from "../../../ui/Button";
import { Icon } from "../../../ui/Icon";
import { Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../../ui/Menu";
import { Select } from "../../../ui/Select";
import { SettingGroup, SettingRow, SettingsHeader } from "../../../ui/Setting";
import { pickProject } from "../../newthread/actions";
import { persist, reveal } from "../../shell/feedback";
import { shortPath } from "../../shell/names";
import { InlineInput } from "../../../ui/InlineInput";
import { isRenaming, startRename } from "../../shell/state";
import { finishWorkspaceRename, removeWorkspace } from "../../sidebar/actions";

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
      leading={<Icon name="workspace" size={16} tone="3" />}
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

export function WorkspacesPage() {
  return (
    <View testID="settings-page-workspaces">
      <SettingsHeader title={t("settings.page.workspaces")} description={t("settings.workspacesHint")} />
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
    </View>
  );
}
