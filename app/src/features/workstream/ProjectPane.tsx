import { View } from "nsh";
import { t } from "nsh/i18n";
import { pressProjectTab, projectTab, setProjectSide, type ProjectTab } from "../../shared/projectPanel";
import { threadKey } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { shortcuts } from "../../shared/shortcuts";
import { FloatingIconButton } from "../../ui/IconButton";
import { KeptPages } from "../../ui/KeptPages";
import { isNarrow } from "../../ui/layout";
import { PageTabs } from "../../ui/PageTabs";
import { pillBarHeight, TitleBar } from "../../ui/TitleBar";
import { PaneInset } from "./parts";
import { ProjectChats } from "./ProjectChats";
import { ProjectFeed } from "./ProjectFeed";
import { ProjectFiles } from "./ProjectFiles";
import { ProjectTasks } from "./ProjectTasks";
import { startTask } from "./taskView";
import { supportsProjectTasks } from "../../store/workstreams";

const labels: Record<ProjectTab, (tasks: boolean) => string> = {
  feed: () => t("workstream.tab.feed"),
  files: () => t("workstream.tab.files"),
  chats: (tasks) => (tasks ? t("workstream.tab.tasks") : t("workstream.tab.chats")),
};
const order: ProjectTab[] = ["feed", "files", "chats"];

function Tab(props: { project: ThreadView; tab: ProjectTab }) {
  const { tab } = props;
  switch (tab) {
    case "feed": return <ProjectFeed project={props.project} />;
    case "files": return <ProjectFiles project={props.project} />;
    case "chats": return <If when={supportsProjectTasks(props.project.envId)} else={<ProjectChats project={props.project} />}><ProjectTasks project={props.project} /></If>;
  }
}

export function ProjectTabs(props: { project: ThreadView }) {
  return (
    <PageTabs variant="capsule" label={t("workstream.title")} value={projectTab(props.project)}
      options={order.map((tab) => ({ value: tab, label: labels[tab](supportsProjectTasks(props.project.envId)), testID: `project-tab-${tab}` }))} onChange={(tab) => pressProjectTab(props.project, tab)} />
  );
}

export function ProjectPane(props: { project: ThreadView; inset: number }) {
  return (
    <PaneInset.Provider value={() => props.inset}>
      <View class="min-h-0 flex-1" testID="project-pane">
        <Each of={[threadKey(props.project)]} key={(owner) => owner}>
          {() => <KeptPages value={projectTab(props.project)}>{(tab) => <Tab project={props.project} tab={tab} />}</KeptPages>}
        </Each>
      </View>
    </PaneInset.Provider>
  );
}

export function ProjectSide(props: { project: ThreadView }) {
  return (
    <View class="relative min-h-0 w-full flex-1 bg-background" testID="project-side">
      <ProjectPane project={props.project} inset={pillBarHeight()} />
      <View class="absolute inset-x-0 top-0 z-20 pointer-events-box-none">
        <TitleBar pill left={isNarrow()} right>
          <If when={supportsProjectTasks(props.project.envId)}>
            <FloatingIconButton icon="plus" label={t("task.new")} testID="project-task-new" onPress={() => startTask(props.project)} />
          </If>
          <View class="flex-1" />
          <FloatingIconButton icon="close" label={t("workbench.hide")} tip={{ shortcut: shortcuts.workbench }} testID="project-side-close" onPress={() => setProjectSide(props.project, false)} />
        </TitleBar>
        <View class="absolute inset-0 items-center justify-center px-12 pointer-events-box-none"><ProjectTabs project={props.project} /></View>
      </View>
    </View>
  );
}
