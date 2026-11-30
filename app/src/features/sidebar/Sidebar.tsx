import { View, Scroll } from "nsh";
import { t } from "nsh/i18n";
import { formatAge } from "../../i18n/format";
import {
  approvals,
  approvalsFor,
  currentThreadId,
  localEnvironment,
  openThread,
  projects,
  source,
  startNewThread,
  threadStatus,
  threadsOf,
  type EnvironmentView,
  type ProjectView,
  type ThreadView,
} from "../../store/client";
import { Glyph } from "../../ui/Glyph";
import { ListItem } from "../../ui/ListItem";
import { TitleBar } from "../../ui/TitleBar";
import { Txt } from "../../ui/Txt";
import { pickProject } from "../newthread/actions";
import { setApprovalsOpen, setDrawerOpen, setSettingsOpen } from "../shell/state";
import { StatusGlyph } from "./StatusGlyph";

export function environmentName(env: EnvironmentView | undefined): string {
  if (!env || env.kind === "local") return t("env.local");
  return env.name;
}

function ThreadRow(props: { thread: ThreadView }) {
  const status = () => threadStatus(props.thread);
  const pending = () => approvalsFor(props.thread.threadId).length > 0;
  const current = () => currentThreadId() === props.thread.threadId;
  const showAge = () => !current() && status() !== "running" && !pending();
  return (
    <ListItem
      testID={`thread-${props.thread.threadId}`}
      label={props.thread.title}
      indent={props.thread.parentThreadId != null}
      muted={props.thread.parentThreadId != null}
      selected={current()}
      leading={<StatusGlyph status={status()} pending={pending()} testID={`glyph-${props.thread.threadId}`} />}
      trailing={
        showAge() ? (
          <Txt size="small" tone="4">
            {formatAge(props.thread.updatedAt, Date.now())}
          </Txt>
        ) : undefined
      }
      onPress={() => {
        openThread(props.thread.threadId, props.thread.envId);
        setDrawerOpen(false);
      }}
    />
  );
}

function Workspace(props: { project: ProjectView }) {
  const ordered = () => {
    const list = threadsOf(props.project);
    const roots = list.filter((thread) => !thread.parentThreadId);
    return roots.flatMap((root) => [root, ...list.filter((thread) => thread.parentThreadId === root.threadId)]);
  };
  return (
    <View class="w-full">
      <View class="mt-3 h-[26px] flex-row items-end gap-1.5 px-2 pb-1">
        <Txt tone="3" shrink lines={1}>
          {props.project.name}
        </Txt>
        <Txt tone="4" shrink lines={1}>
          {environmentName(localEnvironment())}
        </Txt>
      </View>
      <If
        when={ordered().length > 0}
        else={
          <View class="px-2 pl-[25px] pt-0.5">
            <Txt size="small" tone="4">
              {t("sidebar.noThreads")}
            </Txt>
          </View>
        }
      >
        <Each of={ordered()} key={(thread) => thread.threadId}>
          {(thread) => <ThreadRow thread={thread()} />}
        </Each>
      </If>
    </View>
  );
}

export function Sidebar() {
  const pendingCount = () => approvals().length;
  return (
    <View testID="sidebar" class="h-full w-full flex-col bg-sidebar px-2 pb-2">
      <TitleBar />
      <ListItem
        testID="nav-new"
        icon="compose"
        label={t("nav.newThread")}
        disabled={source() !== "live"}
        onPress={() => {
          setDrawerOpen(false);
          startNewThread();
        }}
      />
      <ListItem
        testID="nav-approvals"
        icon="shield"
        label={t("nav.approvals")}
        onPress={() => {
          setDrawerOpen(false);
          setApprovalsOpen(true);
        }}
        trailing={
          pendingCount() > 0 ? (
            <>
              <Glyph kind="warning" />
              <Txt tone="2" tabular testID="approvals-count">
                {String(pendingCount())}
              </Txt>
            </>
          ) : undefined
        }
      />
      <Scroll class="mt-1 flex-1" contentClass="pb-1.5">
        <If
          when={projects().length > 0}
          else={
            <View class="px-2 pt-3">
              <Txt size="small" tone="4">
                {t("sidebar.noProjects")}
              </Txt>
            </View>
          }
        >
          <Each of={projects()} key={(project) => project.projectId}>
            {(project) => <Workspace project={project()} />}
          </Each>
        </If>
        <If when={source() === "live"}>
          <View class="mt-3">
            <ListItem testID="nav-add-project" icon="plus" label={t("sidebar.addProject")} onPress={pickProject} />
          </View>
        </If>
      </Scroll>
      <ListItem
        testID="nav-settings"
        icon="sliders"
        label={t("nav.settings")}
        onPress={() => {
          setDrawerOpen(false);
          setSettingsOpen(true);
        }}
      />
    </View>
  );
}
