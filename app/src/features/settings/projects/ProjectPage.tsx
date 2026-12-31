import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { desktopText } from "../../../i18n/locale";
import { persist, reveal } from "../../../shared/feedback";
import { machineName, shortPath } from "../../../shared/names";
import { isRenaming, startRename } from "../../../shared/rename";
import { environmentOf, environments, hasPermission, LOCAL, projectKey, settingsIn } from "../../../store/session";
import { updateSettingsIn } from "../../../store/settings";
import { setProjectSparsePatterns, setProjectTrackedFolders } from "../../../store/threads";
import type { BranchNamingMode, ProjectView, TrackedFolderView } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { Icon } from "../../../ui/Icon";
import { IconButton } from "../../../ui/IconButton";
import { InlineInput } from "../../../ui/InlineInput";
import { Menu, MenuItem } from "../../../ui/Menu";
import { Select } from "../../../ui/Select";
import { AddRow, RowEnd, SettingGroup } from "../../../ui/Setting";
import { TextField } from "../../../ui/TextField";
import { FolderChooserDialog, trackFolder, TrackedFolderLine, type FolderChoice } from "../../newthread/FolderChooser";
import { folderOf } from "../../newthread/projectQuery";
import { finishWorkspaceRename, removeWorkspace } from "../../sidebar/actions";
import { branchNamingFields } from "../BranchNamingFields";
import { openSubpage } from "../navigation";
import { Row, settingText, Target, type SettingEntry } from "../rows";
import { SubpageHeader } from "../SubpageHeader";
import { settingsWritable } from "../../environments/target";
import { alwaysShown, branchNamingOf, optionalOverrides, overrideWritable, projectOverrides, type OverrideKey } from "./overrides";

function forProject(project: ProjectView, entry: SettingEntry): SettingEntry {
  return {
    ...entry,
    id: `${entry.id}-${projectKey(project)}`,
    context: project.name,
    terms: (locale) => [...entry.terms(locale), project.name],
    subpage: { kind: "project", envId: project.envId, projectId: project.projectId },
  };
}

const folders = {
  extra: settingText("settings.workspace.extraFolders", { keywords: ["add-dir", "writable roots"] }),
  sparse: settingText("settings.workspace.sparsePatterns", { keywords: ["Git", "sparse checkout"] }),
};

const settingsOf = (project: ProjectView) => settingText("settings.project.settings", {
  scope: projectKey(project),
  label: project.name,
  aliases: ["settings.workspace.rename", "settings.workspace.remove", (locale) => desktopText("settings.workspace.reveal", locale)],
  subpage: { kind: "project", envId: project.envId, projectId: project.projectId },
});

export const projectRows = (project: ProjectView): SettingEntry[] => [
  settingsOf(project),
  ...[...alwaysShown, ...optionalOverrides.filter((key) => projectOverrides[key].value(project) !== null)]
    .map((key) => forProject(project, projectOverrides[key].entry)),
  forProject(project, folders.extra),
  forProject(project, folders.sparse),
];

const inherit = "";

function OverrideRow(props: { project: ProjectView; name: OverrideKey }) {
  const item = () => projectOverrides[props.name];
  const optional = () => !alwaysShown.includes(props.name);
  const value = () => item().value(props.project);
  const options = () => item().options(props.project);
  const machineValue = () => item().machineLabel?.(props.project.envId)
    ?? options().find((option) => option.value === item().machine(props.project.envId))?.label ?? "";
  const writable = () => overrideWritable(props.name, props.project.envId);
  const branch = props.name === "branchNaming" ? branchFields(props.project) : undefined;
  const shown = () => {
    const current = value();
    const missing = current !== null && !options().some((option) => option.value === current);
    return [
      ...(optional() ? [] : [{ value: inherit, label: t("settings.project.sameAs", { value: machineValue() }) }]),
      ...options(),
      ...(missing ? [{ value: current, label: current, disabled: true }] : []),
    ];
  };
  return (
    <Row entry={forProject(props.project, item().entry)} title={item().entry.label()} description={branch?.example()} body={branch?.body()}>
      <Select
        testID={`project-setting-${props.name}`}
        label={item().entry.label()}
        value={value() ?? inherit}
        disabled={!writable()}
        options={shown()}
        onChange={(next) => persist(item().save(props.project, next === inherit ? null : next))}
      />
      <If when={optional()}>
        <RowEnd>
          <IconButton icon="close" disabled={!writable()} testID={`project-setting-${props.name}-remove`}
            label={t("settings.project.useMachine", { setting: item().entry.label() })} onPress={() => persist(item().save(props.project, null))} />
        </RowEnd>
      </If>
    </Row>
  );
}

function branchFields(project: ProjectView) {
  const machine = () => settingsIn(project.envId);
  const mode = (): BranchNamingMode => branchNamingOf(project)?.mode ?? machine().branchNamingMode;
  return branchNamingFields({
    mode,
    prefix: () => branchNamingOf(project)?.prefix ?? machine().branchNamePrefix,
    instructions: () => branchNamingOf(project)?.instructions ?? machine().branchNameInstructions,
    disabled: () => !settingsWritable(project.envId),
    save: (patch) => updateSettingsIn(project.envId, { branch_naming: { project_id: project.projectId, ...patch } }),
  });
}

function MoreSettings(props: { project: ProjectView }) {
  const rest = () => optionalOverrides.filter((key) => projectOverrides[key].value(props.project) === null);
  return (
    <If when={rest().length > 0}>
      <Menu label={t("settings.project.more")} trigger={<AddRow label={t("settings.project.more")} testID="project-setting-add" />}>
        <Each of={rest()} key={(key) => key}>
          {(key) => (
            <MenuItem label={projectOverrides[key()].entry.label()} testID={`project-setting-add-${key()}`}
              disabled={!overrideWritable(key(), props.project.envId)}
              onSelect={() => persist(projectOverrides[key()].save(props.project, projectOverrides[key()].machine(props.project.envId)))} />
          )}
        </Each>
      </Menu>
    </If>
  );
}

function ExtraFolders(props: { project: ProjectView }) {
  const choosing = signal(false);
  const allowed = () => hasPermission(props.project.envId, "operate");
  const listed = computed(() => props.project.trackedFolders.length > 0);
  const save = (next: TrackedFolderView[]) => persist(setProjectTrackedFolders(props.project, next));
  const choice = (): FolderChoice | null => choosing() ? {
    envId: props.project.envId,
    start: folderOf(props.project.workspaceRoot) || "/",
    title: t("addProject.chooseExtra"),
    confirm: t("addProject.addHere"),
    onChoose: (path) => {
      const next = trackFolder(props.project.trackedFolders, props.project.workspaceRoot, path);
      if (typeof next === "string") return next;
      choosing.set(false);
      save(next);
    },
  } : null;
  return (
    <>
      <Row entry={forProject(props.project, folders.extra)} title={folders.extra.label()} description={t("addProject.extraTip")} testID={`workspace-${props.project.projectId}-extra`}
        body={listed() ? (
          <View class="gap-1.5">
            <Each of={props.project.trackedFolders} key={(folder) => folder.path}>
              {(folder, index) => (
                <TrackedFolderLine folder={folder()} testID={`workspace-${props.project.projectId}-extra-${index()}`} disabled={!allowed()}
                  onRemove={() => save(props.project.trackedFolders.filter((item) => item.path !== folder().path))} />
              )}
            </Each>
          </View>
        ) : undefined}>
        <Button variant="outline" icon="plus" label={t("addProject.addExtra")} disabled={!allowed()} testID={`workspace-${props.project.projectId}-extra-add`}
          onPress={() => choosing.set(true)} />
      </Row>
      <FolderChooserDialog choice={choice()} onClose={() => choosing.set(false)} />
    </>
  );
}

export function ProjectPage(props: { project: ProjectView }) {
  const project = () => props.project;
  const renaming = computed(() => isRenaming(projectKey(project()), "settings"));
  const operable = () => hasPermission(project().envId, "operate");
  const own = () => optionalOverrides.filter((key) => projectOverrides[key].value(project()) !== null);
  const where = () => environments().length > 1
    ? t("settings.workspace.onEnvironment", { env: machineName(environmentOf(project().envId)), path: shortPath(project().workspaceRoot) })
    : shortPath(project().workspaceRoot);
  return (
    <View testID="settings-page-project">
      <Target entry={settingsOf(project())}>
        <SubpageHeader
          parent={t("settings.page.projects")}
          title={project().name}
          description={where()}
          lead={<Icon name="folder" size={16} tone="3" />}
          editor={renaming() ? (
            <InlineInput testID="project-rename-field" value={project().name} label={t("settings.workspace.rename")}
              onDone={(value) => finishWorkspaceRename(project(), value)} />
          ) : undefined}
          trailing={
            <>
              <Button variant="outline" label={t("settings.workspace.rename")} disabled={!operable()} testID="project-rename"
                onPress={() => startRename(projectKey(project()), "settings")} />
              <If when={project().envId === LOCAL}>
                <Button variant="outline" label={desktopText("settings.workspace.reveal")} testID="project-reveal" onPress={() => reveal(project().workspaceRoot)} />
              </If>
            </>
          }
        />
      </Target>
      <SettingGroup label={t("settings.group.newChats")}>
        <Each of={[...alwaysShown, ...own()]} key={(key) => key}>
          {(key) => <OverrideRow project={project()} name={key()} />}
        </Each>
        <MoreSettings project={project()} />
      </SettingGroup>
      <SettingGroup label={t("settings.project.folders")}>
        <ExtraFolders project={project()} />
        <Row entry={forProject(project(), folders.sparse)} title={folders.sparse.label()}>
          <TextField testID="setting-worktree-sparse-patterns" label={folders.sparse.label()}
            value={project().worktreeSparsePatternsPath ?? ""} placeholder={t("settings.workspace.sparsePatternsPlaceholder")}
            mono width="medium" disabled={!operable()} onCommit={(value) => persist(setProjectSparsePatterns(project(), value.trim() || null))} />
        </Row>
      </SettingGroup>
      <View class="flex-row pt-5">
        <Button variant="outline" label={t("settings.project.remove")} disabled={!operable()} testID="project-remove"
          onPress={() => void removeWorkspace(project()).then(() => {
            if (!environmentOf(project().envId)) openSubpage(null);
          })} />
      </View>
    </View>
  );
}
