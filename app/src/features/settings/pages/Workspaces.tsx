import { View } from "nsh";
import { t } from "nsh/i18n";
import { Row, settingText, Target } from "../rows";
import { agents, setProjectAgent, settings, source, workspaces, type ProjectView } from "../../../store/client";
import { Button } from "../../../ui/Button";
import { Icon } from "../../../ui/Icon";
import { Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../../ui/Menu";
import { Select } from "../../../ui/Select";
import { SettingGroup, SettingRow, SettingsHeader } from "../../../ui/Setting";
import { pickProject } from "../../newthread/actions";
import { saveSetting } from "../save";
import { reveal } from "../../shell/feedback";
import { shortPath } from "../../shell/names";
import { InlineInput } from "../../../ui/InlineInput";
import { isRenaming, startRename } from "../../shell/state";
import { finishWorkspaceRename, removeWorkspace } from "../../sidebar/actions";

const addWorkspace = settingText("settings.workspace.add");
const workspaceEntry = (project: ProjectView) => settingText("settings.workspace.agent", {
  scope: project.projectId,
  context: project.name,
  aliases: ["settings.workspace.rename", "settings.workspace.reveal", "settings.workspace.remove"],
  keywords: [project.name],
});

export const workspacesRows = () => [addWorkspace, ...workspaces().map(workspaceEntry)];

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

export function WorkspacesPage() {
  return (
    <View testID="settings-page-workspaces">
      <SettingsHeader title={t("settings.page.workspaces")} description={t("settings.workspacesHint")} />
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
    </View>
  );
}
