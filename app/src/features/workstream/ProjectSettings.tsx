import { View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { threadTitle } from "../../shared/names";
import type { ThreadView } from "../../store/types";
import { Dialog } from "../../ui/Dialog";
import { IconButton } from "../../ui/IconButton";
import type { IconName } from "../../ui/icons";
import { isNarrow } from "../../ui/layout";
import { ListItem } from "../../ui/ListItem";
import { PageTabs } from "../../ui/PageTabs";
import { HeadEnd } from "../../ui/Setting";
import { Txt } from "../../ui/Txt";
import { closeWorkstreamDialog, projectSettingsPage, showProjectSettings, type ProjectSettingsPage } from "./actions";
import { MemoryPage } from "./MemoryPage";
import { RoutinesPage } from "./RoutineList";
import { BriefPage, GeneralPage, RepositoriesPage } from "./SettingsPages";

const pages: Record<ProjectSettingsPage, { icon: IconName; label: () => string; view: (project: () => ThreadView) => JSX.Element }> = {
  general: { icon: "settings", label: () => t("workstream.page.general"), view: (project) => <GeneralPage project={project()} /> },
  brief: { icon: "details", label: () => t("workstream.page.brief"), view: (project) => <BriefPage project={project()} /> },
  memory: { icon: "history", label: () => t("workstream.page.memory"), view: (project) => <MemoryPage project={project()} /> },
  routines: { icon: "play", label: () => t("workstream.routines"), view: (project) => <RoutinesPage project={project()} /> },
  repositories: { icon: "folder", label: () => t("workstream.page.repositories"), view: (project) => <RepositoriesPage project={project()} /> },
};
const order: ProjectSettingsPage[] = ["general", "brief", "memory", "routines", "repositories"];

export function ProjectSettings(props: { project: ThreadView }) {
  return (
    <Dialog open size="pages" testID="project-settings" title={t("workstream.settings")} dismissLabel={t("common.close")} onOpenChange={(open) => { if (!open) closeWorkstreamDialog(); }}>
      <View class="h-full min-h-0 w-full">
        <View class="h-11 shrink-0 flex-row items-center border-b border-line-1 pl-4 pr-2">
          <Txt size="title" weight="semibold" grow lines={1} testID="dialog-title">{threadTitle(props.project)}</Txt>
          <HeadEnd><IconButton icon="close" label={t("common.close")} testID="dialog-close" onPress={closeWorkstreamDialog} /></HeadEnd>
        </View>
        <View class="min-h-0 flex-1" classList={{ "flex-row": !isNarrow() }}>
          <If when={!isNarrow()} else={
            <View class="border-b border-line-1 px-2 py-1.5">
              <PageTabs variant="pill" label={t("workstream.settings")} value={projectSettingsPage()} options={order.map((page) => ({ value: page, label: pages[page].label(), testID: `project-settings-${page}` }))} onChange={showProjectSettings} />
            </View>
          }>
            <View class="w-42 shrink-0 gap-px border-r border-line-1 p-2">
              <Each of={order}>
                {(page) => <ListItem icon={pages[page()].icon} label={pages[page()].label()} selected={projectSettingsPage() === page()} testID={`project-settings-${page()}`} onPress={() => showProjectSettings(page())} />}
              </Each>
            </View>
          </If>
          <View class="min-h-0 min-w-0 flex-1">
            <Each of={[projectSettingsPage()]}>{(page) => pages[page()].view(() => props.project)}</Each>
          </View>
        </View>
      </View>
    </Dialog>
  );
}
