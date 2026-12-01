import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../../i18n/format";
import {
  agents,
  projects,
  removeProject,
  renameProject,
  revealPath,
  setProjectAgent,
  settings,
  source,
  threadsOf,
  type ProjectView,
} from "../../../store/client";
import { Button } from "../../../ui/Button";
import { Icon } from "../../../ui/Icon";
import { Menu, MenuItem, MenuSeparator } from "../../../ui/Menu";
import { Select } from "../../../ui/Select";
import { SettingGroup, SettingRow, SettingsHeader } from "../../../ui/Setting";
import { TextField } from "../../../ui/TextField";
import { pickProject } from "../../newthread/actions";
import { askConfirm } from "../../shell/confirm";
import { persist, shortPath } from "../common";

function MoreTrigger() {
  return (
    <View class="group size-[26px] items-center justify-center rounded-(--radius-row) hover:bg-surface-2 aria-expanded:bg-surface-2">
      <Icon name="more" size={16} tone="3" hoverTone="1" />
    </View>
  );
}

function WorkspaceRow(props: { project: ProjectView }) {
  const renaming = signal(false);
  const live = () => source() === "live";
  const fallbackAgent = () => agents().find((agent) => agent.agentId === settings().defaultAgentId)?.name ?? "";
  const remove = async () => {
    const count = threadsOf(props.project).length;
    const ok = await askConfirm({
      title: t("settings.workspace.removeTitle", { name: props.project.name }),
      body: tn("settings.workspace.removeBody", count),
      action: t("settings.workspace.remove"),
      destructive: true,
    });
    if (ok) persist(removeProject(props.project));
  };
  return (
    <SettingRow
      title={props.project.name}
      description={shortPath(props.project.workspaceRoot)}
      clamp
      testID={`workspace-${props.project.projectId}`}
      leading={<Icon name="folder" size={16} tone="3" />}
      detail={
        <If when={renaming()}>
          <View class="flex-row pt-1">
            <TextField
              label={t("settings.workspace.rename")}
              placeholder={props.project.name}
              value={props.project.name}
              onCommit={(name) => {
                renaming.set(false);
                if (name.trim()) persist(renameProject(props.project, name.trim()));
              }}
            />
          </View>
        </If>
      }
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
      <Menu label={t("settings.workspace.more")} align="end" width="narrow" trigger={<MoreTrigger />} testID={`workspace-${props.project.projectId}-more`}>
        <MenuItem label={t("settings.workspace.rename")} disabled={!live()} onSelect={() => renaming.set(true)} />
        <MenuItem label={t("settings.workspace.reveal")} onSelect={() => revealPath(props.project.workspaceRoot)} />
        <MenuSeparator />
        <MenuItem label={t("settings.workspace.remove")} disabled={!live()} onSelect={() => void remove()} testID={`workspace-${props.project.projectId}-remove`} />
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
        <If when={projects().length > 0} else={<SettingRow title={t("settings.workspace.none")} description={t("settings.workspace.noneHint")} />}>
          <Each of={projects()} key={(project) => project.projectId}>
            {(project) => <WorkspaceRow project={project()} />}
          </Each>
        </If>
      </SettingGroup>
    </View>
  );
}
