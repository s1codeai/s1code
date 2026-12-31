import { computed, View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../../i18n/format";
import { settingsSubpage } from "../../../shared/dialogs";
import { persist } from "../../../shared/feedback";
import { shortPath } from "../../../shared/names";
import { hasPermission, projectKey, unanswered, workspacesIn } from "../../../store/session";
import { updateSettingsIn } from "../../../store/settings";
import type { ProjectView } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { Icon } from "../../../ui/Icon";
import { ContextMenu } from "../../../ui/Menu";
import { SettingGroup, SettingRow, SettingsHeader, RowArrow } from "../../../ui/Setting";
import { TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { VirtualRows } from "../../../ui/VirtualRows";
import { SkeletonRows } from "../../../ui/Skeleton";
import { scopedSettings, settingsTarget, settingsWritable } from "../../environments/target";
import { addProjectIn } from "../../newthread/actions";
import { openSubpage } from "../navigation";
import { ownSettings } from "../projects/overrides";
import { ProjectPage, projectRows } from "../projects/ProjectPage";
import { WorkspaceMenu } from "../../sidebar/WorkspaceMenu";
import { openImport } from "../../welcome/importVisit";
import { LinkRow, Row, settingText, SwitchRow, Target } from "../rows";
import { SettingsScope } from "../SettingsScope";

const rows = {
  add: settingText("settings.project.add"),
  history: settingText("welcome.history", { keywords: ["import projects", "导入项目", "history", "历史"] }),
  base: settingText("settings.project.base"),
  layout: settingText("settings.project.hostFolders", { keywords: ["ghq"] }),
};

const projects = () => workspacesIn(settingsTarget());

export const projectsRows = () => [...Object.values(rows), ...projects().flatMap(projectRows)];

function ProjectRow(props: { project: ProjectView }) {
  const own = () => ownSettings(props.project).length;
  return (
    <ContextMenu trigger={<SettingRow
      testID={`workspace-${props.project.projectId}`}
      title={props.project.name}
      detail={<Txt size="small" tone="3" lines={1} middle>{shortPath(props.project.workspaceRoot)}</Txt>}
      leading={<Icon name="folder" size={16} tone="3" />}
      onPress={() => openSubpage({ kind: "project", envId: props.project.envId, projectId: props.project.projectId })}
    >
      <If when={own() > 0}><Txt size="small" tone="3" lines={1}>{tn("settings.project.own", own())}</Txt></If>
      <RowArrow />
    </SettingRow>}>
      <WorkspaceMenu project={props.project} renameIn="settings" />
    </ContextMenu>
  );
}

function ListPage() {
  const shown = computed(projects);
  return (
    <View testID="settings-page-projects">
      <SettingsHeader
        title={t("settings.page.projects")}
        trailing={
          <>
            <SettingsScope />
            <Target entry={rows.add}>
              <Button variant="outline" icon="plus" label={rows.add.label()} disabled={!hasPermission(settingsTarget(), "operate")}
                onPress={() => addProjectIn(settingsTarget())} testID="workspace-add" />
            </Target>
          </>
        }
      />
      <SettingGroup>
        <If when={shown().length > 0} else={
          <If when={unanswered(settingsTarget())} else={<SettingRow title={t("settings.project.none")} description={t("settings.project.noneHint")} />}>
            <SkeletonRows look="setting" count={3} label={t("settings.page.projects")} testID="workspaces-loading" />
          </If>
        }>
          <VirtualRows each={shown()} keyExtractor={projectKey} estimatedItemSize={61}>
            {(project) => <ProjectRow project={project()} />}
          </VirtualRows>
        </If>
      </SettingGroup>
      <SettingGroup>
        <LinkRow entry={rows.history} description={t("welcome.historyHint")} testID="workspace-import"
          disabled={!hasPermission(settingsTarget(), "operate")} onPress={() => openImport(settingsTarget())} />
      </SettingGroup>
      <SettingGroup label={t("settings.project.newProjects")}>
        <Row entry={rows.base}>
          <TextField testID="setting-clone-base" label={rows.base.label()} placeholder={t("clone.basePlaceholder")}
            width="medium" mono value={scopedSettings().addProjectBaseDirectory} disabled={!settingsWritable()}
            onCommit={(directory) => persist(updateSettingsIn(settingsTarget(), { add_project_base_directory: directory }))} />
        </Row>
        <SwitchRow entry={rows.layout} testID="setting-clone-host-folders" description={t("settings.project.hostFoldersHint")}
          checked={scopedSettings().ghqCloneLayout} disabled={!settingsWritable()}
          save={(enabled) => updateSettingsIn(settingsTarget(), { ghq_clone_layout: enabled })} />
      </SettingGroup>
    </View>
  );
}

export function ProjectsPage() {
  const open = computed(() => {
    const subpage = settingsSubpage();
    return subpage?.kind === "project" ? workspacesIn(subpage.envId).filter((project) => project.projectId === subpage.projectId) : [];
  });
  return (
    <If when={open().length > 0} else={<ListPage />}>
      <Each of={open()} key={projectKey}>{(project) => <ProjectPage project={project()} />}</Each>
    </If>
  );
}
