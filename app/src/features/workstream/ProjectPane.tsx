import { untracked, View } from "nsh";
import { t } from "nsh/i18n";
import { leaveProjectPage, pressProjectTab, projectDepth, projectPage, projectTab, showProjectTab, type ProjectPage, type ProjectTab } from "../../shared/projectPanel";
import { threadKey } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { Turned } from "../../ui/motion";
import { PageTabs } from "../../ui/PageTabs";
import { MemoryLinesPage } from "./MemoryLines";
import { PaneInset } from "./parts";
import { ProjectChats } from "./ProjectChats";
import { ProjectFeed } from "./ProjectFeed";
import { ProjectFiles } from "./ProjectFiles";
import { RoutinePage } from "./ProjectRoutines";
import { BriefView } from "./SettingsPages";
import { WatchPage } from "./WatchPage";

const labels: Record<ProjectTab, () => string> = {
  feed: () => t("workstream.tab.feed"),
  files: () => t("workstream.tab.files"),
  chats: () => t("workstream.tab.chats"),
};
const order: ProjectTab[] = ["feed", "files", "chats"];

function Tab(props: { project: ThreadView; tab: ProjectTab }) {
  const { tab } = props;
  switch (tab) {
    case "feed": return <ProjectFeed project={props.project} />;
    case "files": return <ProjectFiles project={props.project} />;
    case "chats": return <ProjectChats project={props.project} />;
  }
}

function Page(props: { project: ThreadView; page: ProjectPage }) {
  const { page } = props;
  switch (page.kind) {
    case "watch": return <WatchPage project={props.project} watchId={page.watchId} />;
    case "routine": return <RoutinePage project={props.project} routineId={page.routineId} onBack={() => leaveProjectPage(props.project)} />;
    case "memory": return <MemoryLinesPage project={props.project} text={page.text} shown={page.shown} />;
    case "brief": return <BriefView project={props.project} />;
  }
}

export function ProjectTabs(props: { project: ThreadView; active: boolean; beside: boolean; onOpen: () => void }) {
  return (
    <PageTabs variant={props.beside ? "pill" : "capsule"} label={t("workstream.title")} value={props.active ? projectTab(props.project) : ""}
      options={order.map((tab) => ({ value: tab as ProjectTab | "", label: labels[tab](), testID: `project-tab-${tab}` }))}
      onChange={(tab) => {
        if (!tab) return;
        if (props.active) pressProjectTab(props.project, tab);
        else showProjectTab(props.project, tab);
        props.onOpen();
      }} />
  );
}

type Spot = { owner: string; tab: ProjectTab; depth: number };

function turned(before: Spot, now: Spot): number | undefined {
  if (before.owner !== now.owner) return undefined;
  return now.depth - before.depth || order.indexOf(now.tab) - order.indexOf(before.tab) || undefined;
}

export function ProjectPane(props: { project: ThreadView; inset: number }) {
  const spot = (): Spot => ({ owner: threadKey(props.project), tab: projectTab(props.project), depth: projectDepth(props.project) });
  const shown = () => ({ ...spot(), page: projectPage(props.project) });
  let last = untracked(spot);
  const from = () => {
    const now = spot();
    const step = turned(last, now);
    last = now;
    return step;
  };
  return (
    <PaneInset.Provider value={() => props.inset}>
      <View class="min-h-0 flex-1" testID="project-pane">
        <Each of={[shown()]} key={({ owner, tab, page }) => `${owner}\n${page ? JSON.stringify(page) : tab}`}>
          {(at) => (
            <Turned from={untracked(from)} class="min-h-0 flex-1">
              <If when={at().page} else={<Tab project={props.project} tab={at().tab} />}>{(page) => <Page project={props.project} page={page()} />}</If>
            </Turned>
          )}
        </Each>
      </View>
    </PaneInset.Provider>
  );
}
