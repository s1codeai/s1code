import { cleanup, View } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { showFloatingChat } from "../../shared/panes";
import { threadOf } from "../../store/session";
import type { ThreadView, WorkstreamFileView } from "../../store/types";
import { pinFile, workstreamBook } from "../../store/workstreams";
import { reportAsync } from "../../shared/feedback";
import { Dialog } from "../../ui/Dialog";
import { FileIcon } from "../../ui/FileIcon";
import { IconButton } from "../../ui/IconButton";
import { isNarrow } from "../../ui/layout";
import { PanelBar, PanelNote } from "../../ui/PanelBar";
import { Txt } from "../../ui/Txt";
import { isMarkdown } from "../workbench/files";
import { MarkdownToggle } from "../thread/FileMarkdown";
import { DownloadButton, FilePreview } from "../thread/openFile";
import { baseName } from "../thread/paths";
import { PullRequestPanel } from "../workbench/PullRequestPanel";
import { linkOwner } from "./actions";
import { fileItem } from "./items";
import { ProjectChatView } from "./ProjectChatView";
import { talkAbout } from "./talk";
import { closeProjectViewer, projectFile, projectViewer } from "./viewer";

function CloseButton() {
  return <IconButton icon="close" label={t("common.close")} testID="project-viewer-close" onPress={closeProjectViewer} />;
}

function FilePage(props: { project: ThreadView; path: string; alone: boolean }) {
  const book = workstreamBook(() => props.project);
  const entry = (): WorkstreamFileView | undefined => book().files.find((file) => file.file === props.path);
  const subject = () => projectFile(props.project, props.path);
  return (
    <View class="min-h-0 min-w-0 flex-1" testID="project-viewer-file">
      <PanelBar height={24}>
        <View class="min-w-0 flex-1 flex-row items-center gap-2 pl-2">
          <FileIcon path={props.path} size={16} />
          <Txt weight="medium" lines={1} shrink>{baseName(props.path)}</Txt>
        </View>
        <If when={isMarkdown(props.path)}><MarkdownToggle /></If>
        <If when={entry()}>
          {(file) => <IconButton icon={file().pinned ? "unpin" : "pin"} label={file().pinned ? t("thread.unpin") : t("thread.pin")} tip testID="project-viewer-pin"
            onPress={() => void reportAsync(pinFile(props.project, file().path, !file().pinned))} />}
        </If>
        <If when={props.alone ? entry() : undefined}>
          {(file) => <IconButton icon="chat" label={t("talk.short")} tip testID="project-viewer-talk" onPress={() => talkAbout(props.project, fileItem(file()))} />}
        </If>
        <DownloadButton subject={subject()} testID="project-viewer-download" />
        <If when={props.alone}><CloseButton /></If>
      </PanelBar>
      <View class="min-h-0 flex-1"><FilePreview subject={subject()} /></View>
    </View>
  );
}

function PullPage(props: { project: ThreadView; url: string }) {
  const owner = () => linkOwner(props.project, props.url);
  const pr = () => owner().pullRequests.find((link) => link.url === props.url);
  return (
    <View class="min-h-0 min-w-0 flex-1" testID="project-viewer-pull">
      <If when={pr()} else={<PanelNote text={t("pr.noLink")} />}>{(link) => <PullRequestPanel thread={owner()} pr={link()} />}</If>
    </View>
  );
}

function Viewed(props: { project: ThreadView }) {
  const view = projectViewer;
  const chat = () => {
    const id = view()?.chatId;
    return id && !isNarrow() ? threadOf(id, props.project.envId) : undefined;
  };
  watch(() => chat()?.threadId, (threadId) => showFloatingChat(threadId ? { envId: props.project.envId, threadId } : null));
  cleanup(() => showFloatingChat(null));
  const file = () => {
    const current = view();
    return current?.kind === "file" ? current.path : undefined;
  };
  const book = workstreamBook(() => props.project);
  const about = () => {
    const entry = book().files.find(({ file: path }) => path === file());
    return entry && fileItem(entry);
  };
  const pull = () => {
    const current = view();
    return current?.kind === "pull" ? current.url : undefined;
  };
  return (
    <>
      <If when={file()}>{(path) => <FilePage project={props.project} path={path()} alone={!chat()} />}</If>
      <If when={pull()}>{(url) => <PullPage project={props.project} url={url()} />}</If>
      <If when={chat()}>
        {(thread) => (
          <View class="h-full w-100 shrink-0 border-l border-line-1">
            <ProjectChatView project={props.project} chat={thread()} about={about()} trail={<CloseButton />} />
          </View>
        )}
      </If>
    </>
  );
}

export function ProjectViewerHost() {
  const project = () => {
    const ref = projectViewer()?.project;
    return ref ? threadOf(ref.threadId, ref.envId) : undefined;
  };
  return (
    <If when={project()}>
      {(thread) => (
        <Dialog open size="stage" testID="project-viewer" title={t("workstream.title")} dismissLabel={t("common.close")} onOpenChange={(open) => { if (!open) closeProjectViewer(); }}>
          <Viewed project={thread()} />
        </Dialog>
      )}
    </If>
  );
}
