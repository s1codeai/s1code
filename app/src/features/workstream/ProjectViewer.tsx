import { computed, untracked } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { reportAsync } from "../../shared/feedback";
import { threadTitle } from "../../shared/names";
import { showFloatingChat } from "../../shared/panes";
import { isRenaming } from "../../shared/rename";
import { fileKey } from "../../store/assets";
import { threadByKey, threadKey } from "../../store/session";
import type { ThreadRef, ThreadView, WorkstreamFileView } from "../../store/types";
import { pinFile, workstreamBook } from "../../store/workstreams";
import { AgentLogo } from "../../ui/AgentLogo";
import { agentKind } from "../../shared/models";
import { Dialog } from "../../ui/Dialog";
import { FileIcon } from "../../ui/FileIcon";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { InlineInput } from "../../ui/InlineInput";
import { PanelNote } from "../../ui/PanelBar";
import { createPickerPanel, SidePickerPanel } from "../composer/ModelPicker";
import { finishThreadRename } from "../sidebar/actions";
import { MarkdownToggle } from "../thread/FileMarkdown";
import { HtmlRenderPanel } from "../thread/HtmlRenderBlock";
import { DownloadButton, FileContent, fileName } from "../thread/openFile";
import { isMarkdown } from "../workbench/files";
import { IssuePane, PullPane } from "../workbench/ForgePanes";
import { linkOwner } from "./actions";
import { besides } from "./files";
import { fileItem } from "./items";
import { MemoryLinesPage } from "./MemoryLines";
import { ChatControls, ProjectChatView } from "./ProjectChatView";
import { RoutinePage } from "./ProjectRoutines";
import { BriefView } from "./SettingsPages";
import { Stage, type Turns } from "./Stage";
import { talkAbout, talkAboutChat } from "./talk";
import { closeProjectViewer, leaveView, makerShown, projectFile, projectViewer, viewed, viewKey, type ProjectView, type ViewedFile } from "./viewer";
import { WatchPage } from "./WatchPage";

function turnsOf(project: ThreadRef, view: ViewedFile, entry: WorkstreamFileView | undefined, files: WorkstreamFileView[]): Turns | undefined {
  const { gallery, subject } = view;
  const views: ViewedFile[] = gallery?.map((file) => ({ ...view, subject: file }))
    ?? (entry ? besides(files, entry.path).map((file) => ({ kind: "file", subject: projectFile(project, file.file), chatId: file.threadId ?? undefined })) : []);
  const key = fileKey(entry && !gallery ? projectFile(project, entry.file) : subject);
  const at = views.findIndex((other) => fileKey(other.subject) === key);
  return at < 0 || views.length < 2 ? undefined : { before: views[at - 1], after: views[at + 1] };
}

function FilePage(props: { project: ThreadView; view: ViewedFile }) {
  const book = workstreamBook(() => props.project);
  const entry = computed(() => {
    const { subject } = props.view;
    return subject.kind === "workspace" ? book().files.find((file) => file.file === subject.path) : undefined;
  });
  const subject = computed(() => {
    const file = entry();
    return file && props.view.subject.kind === "workspace" ? { ...projectFile(props.project, file.file, file.modifiedAt), line: props.view.subject.line } : props.view.subject;
  });
  const name = () => fileName(subject());
  const turns = computed(() => turnsOf(props.project, props.view, entry(), book().files));
  return (
    <Stage project={props.project} testID="project-viewer-file" title={name()} icon={<FileIcon path={name()} size={16} />} turns={turns()} actions={<>
      <If when={!props.view.source && isMarkdown(name())}><MarkdownToggle /></If>
      <If when={entry()}>
        {(file) => <>
          <IconButton icon={file().pinned ? "unpin" : "pin"} label={file().pinned ? t("thread.unpin") : t("thread.pin")} tip testID="project-viewer-pin"
            onPress={() => void reportAsync(pinFile(props.project, file().path, !file().pinned))} />
          <IconButton icon="chat" label={t("talk.short")} tip testID="project-viewer-talk" onPress={() => talkAbout(props.project, fileItem(file()))} />
        </>}
      </If>
      <DownloadButton subject={subject()} testID="project-viewer-download" />
    </>}>
      <Each of={[{ subject: subject(), source: props.view.source }]} key={(shown) => `${fileKey(shown.subject)}\n${shown.source === true}\n${entry()?.modifiedAt ?? ""}`}>
        {(shown) => <FileContent subject={shown().subject} source={shown().source} />}
      </Each>
    </Stage>
  );
}

function ChatPage(props: { project: ThreadView; chat: ThreadView; model?: boolean }) {
  const picker = createPickerPanel();
  const chooseModel = () => picker.set({});
  if (untracked(() => props.model)) chooseModel();
  const renaming = computed(() => isRenaming(threadKey(props.chat), "panel"));
  const editor = () => <InlineInput testID="project-chat-title-input" value={props.chat.title} label={t("more.rename")} onDone={(value) => finishThreadRename(props.chat, value)} />;
  return (
    <SidePickerPanel.Provider value={picker}>
      <Stage project={props.project} testID="project-viewer-chat" title={threadTitle(props.chat)}
        icon={<AgentLogo kind={agentKind(props.chat.agentId, props.chat.envId)} cloud={props.chat.cloud} size={16} mono="1" />}
        editor={renaming() ? editor() : undefined}
        actions={<ChatControls project={props.project} chat={props.chat} onModel={chooseModel} />}>
        <ProjectChatView project={props.project} chat={props.chat} />
      </Stage>
    </SidePickerPanel.Provider>
  );
}

function Talk(props: { project: ThreadView; chat: ThreadView }) {
  return (
    <If when={props.chat.threadId !== props.project.threadId}>
      <IconButton icon="chat" label={t("talk.short")} tip testID="project-viewer-talk" onPress={() => talkAboutChat(props.project, props.chat)} />
    </If>
  );
}

const live = (chat: ThreadRef) => threadByKey(threadKey(chat));

function Viewed(props: { project: ThreadView; view: ProjectView }) {
  const { project, view } = props;
  const gone = (text: string) => <PanelNote text={text} />;
  switch (view.kind) {
    case "file": return <FilePage project={project} view={view} />;
    case "render":
      return (
        <Stage project={project} testID="project-viewer-render" title={view.title} icon={<Icon name="web" tone="2" />}>
          <HtmlRenderPanel pane={{ ...view.chat, attachmentId: view.attachmentId, title: view.title }} />
        </Stage>
      );
    case "pull": {
      const owner = () => {
        const chat = live(view.chat);
        return chat?.pullRequests.some((pr) => pr.url === view.url || pr.url === view.stackAnchor) || view.issueAnchor ? chat ?? project : linkOwner(project, view.url);
      };
      return (
        <Stage project={project} testID="project-viewer-pull" title={t("pr.number", { number: view.number })} icon={<Icon name="pull-request" tone="2" />} actions={<Talk project={project} chat={owner()} />}>
          <PullPane thread={owner()} place={view} none={gone(t("pr.noLink"))} />
        </Stage>
      );
    }
    case "issue": {
      const owner = () => live(view.chat) ?? project;
      return (
        <Stage project={project} testID="project-viewer-issue" title={view.displayKey} icon={<Icon name="pending" tone="2" />} actions={<Talk project={project} chat={owner()} />}>
          <IssuePane thread={owner()} url={view.url} none={gone(t("issue.noLink"))} />
        </Stage>
      );
    }
    case "chat":
      return <If when={live(view.chat)}>{(chat) => <ChatPage project={project} chat={chat()} model={view.model} />}</If>;
    case "watch": return <WatchPage project={project} watchId={view.watchId} />;
    case "routine": return <RoutinePage project={project} routineId={view.routineId} onBack={leaveView} />;
    case "memory": return <MemoryLinesPage project={project} text={view.text} shown={view.shown} />;
    case "brief": return <BriefView project={project} />;
  }
}

export function ProjectViewerHost() {
  const project = () => {
    const ref = projectViewer()?.project;
    return ref && live(ref);
  };
  const beside = computed(() => {
    const view = viewed();
    if (view?.kind === "chat") return view.chat;
    const maker = makerShown();
    const ref = projectViewer()?.project;
    return maker && ref ? { envId: ref.envId, threadId: maker } : null;
  });
  watch(beside, (chat) => showFloatingChat(chat));
  const gone = () => {
    const view = viewed();
    return view?.kind === "chat" && !live(view.chat);
  };
  watch(computed(gone), (left) => { if (left) leaveView(); });
  return (
    <If when={project()}>
      {(thread) => (
        <Dialog open size="stage" testID="project-viewer" title={t("workstream.title")} dismissLabel={t("common.close")} onOpenChange={(open) => { if (!open) closeProjectViewer(); }}>
          <Each of={viewed() ? [viewed() as ProjectView] : []} key={(view) => `${viewKey(view)}\n${view.kind === "file" && view.subject.kind === "workspace" ? view.subject.line ?? "" : ""}`}>{(view) => <Viewed project={thread()} view={untracked(view)} />}</Each>
        </Dialog>
      )}
    </If>
  );
}
