import { platform, untracked, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { desktopText } from "../../i18n/locale";
import { isPicture, isPictureFile } from "../../lib/pictures";
import { CopyMenu, type CopyEntry } from "../../shared/CopyMenu";
import { copyFrom, reportAsync } from "../../shared/feedback";
import { openAssetPanel } from "../../shared/panes";
import { fileAction, fileKind, fileText, storedPath, type AttachmentSubject, type FileSubject, type WorkspaceSubject } from "../../store/assets";
import { nativeBrowser } from "../../store/browser";
import { imageData } from "../../store/images";
import { currentEnvId, currentThreadId } from "../../store/selection";
import { absolutePath, isHostPath, LOCAL, threadOf } from "../../store/session";
import type { PreviewKind, ThreadView } from "../../store/types";
import type { FailureSlot } from "../../ui/failure";
import { ContextMenu, MenuItem, MenuSeparator } from "../../ui/Menu";
import { ResultContext, ResultItems } from "../../ui/Result";
import { downloadFile } from "../thread/openFile";
import { canOpenEditor, hasFileManager, openInEditor } from "./editors";
import { AddItems, recordActions } from "./SelectionMenu";
import { mentionRecord, type SelectionRecord } from "./selection";

const readable: Record<PreviewKind, boolean> = {
  text: true, html: true, mermaid: true, image: false, audio: false, video: false, pdf: false, model: false, file: false,
};

type FileProps = { subject: FileSubject; dir?: boolean };

const threadFor = ({ envId, threadId }: FileSubject): ThreadView | undefined => threadId ? threadOf(threadId, envId) : undefined;
const stored = (subject: AttachmentSubject) => nativeBrowser && subject.envId === LOCAL;

function workspaceEntries(subject: WorkspaceSubject): CopyEntry[] {
  return [
    { what: "path", text: () => absolutePath(threadFor(subject), subject.path) },
    ...(isHostPath(subject.path) ? [] : [{ what: "relativePath" as const, text: () => subject.path }]),
  ];
}

export function copyEntries(subject: FileSubject, dir = false): CopyEntry[] {
  const kind = dir ? undefined : fileKind(subject);
  const { envId, threadId } = subject;
  const image = (): CopyEntry[] => subject.kind === "workspace" && threadId && isPictureFile(subject.path)
    ? [{ what: "image", read: () => imageData({ kind: "workspace", envId, threadId, path: subject.path }) }] : [];
  const path = (): CopyEntry[] => {
    if (subject.kind === "workspace") return workspaceEntries(subject);
    return stored(subject) ? [{ what: "path", load: () => storedPath(subject).then((text) => ({ text })) }] : [];
  };
  return [
    ...(kind === "image" ? image() : []),
    ...path(),
    ...(kind && readable[kind] ? [{ what: "contents" as const, load: () => fileText(subject) }] : []),
  ];
}

type Place = { editor?: () => void; reveal?: () => void; download: boolean };

export const downloads = (subject: FileSubject) => subject.kind === "attachment" || platform.os === "web" || subject.envId !== LOCAL;

export function FilePlaceItems(props: FileProps) {
  const subject = untracked(() => props.subject);
  const place = untracked((): Place => {
    const thread = threadFor(subject);
    if (subject.kind === "attachment") {
      return { reveal: stored(subject) ? () => void reportAsync(fileAction(subject, "reveal")) : undefined, download: true };
    }
    const manager = thread && hasFileManager(thread);
    return {
      editor: thread && canOpenEditor(thread) ? () => openInEditor(thread, undefined, subject.path) : undefined,
      reveal: manager ? () => openInEditor(thread, "finder", subject.path) : undefined,
      download: !props.dir && downloads(subject),
    };
  });
  return (
    <>
      <If when={place.editor}>
        {(run) => <MenuItem icon="code" label={t("files.openInEditor")} testID="file-open-editor" onSelect={() => run()()} />}
      </If>
      <If when={place.reveal}>
        {(run) => <MenuItem icon="folder-open" label={desktopText("files.revealInFinder")} testID="file-reveal" onSelect={() => run()()} />}
      </If>
      <If when={place.download}>
        <MenuItem icon="download" label={t("files.download")} testID="file-menu-download" onSelect={() => void downloadFile(subject)} />
      </If>
    </>
  );
}

export function FileUseItems(props: FileProps & { record?: () => SelectionRecord | null; aside?: boolean }) {
  const { adding, entries } = untracked(() => {
    const { subject } = props;
    const { envId, threadId } = subject;
    const here = envId === currentEnvId() && threadId === currentThreadId();
    const record = () => props.record?.() ?? mentionRecord(subject.kind === "workspace" ? subject.path : subject.attachment.name);
    return { adding: here && subject.kind === "workspace" ? recordActions(record) : {}, entries: copyEntries(subject, props.dir) };
  });
  return (
    <>
      <AddItems chat={adding.chat} side={props.aside === false ? undefined : adding.side} testID="file" />
      <CopyMenu entries={entries} />
    </>
  );
}

function SentImageItems(props: { subject: AttachmentSubject; open?: () => void }) {
  const subject = untracked(() => props.subject);
  const { envId, threadId, attachment } = subject;
  const picture = isPicture(attachment.mimeType);
  const read = picture ? () => imageData({ kind: "attachment", envId, threadId, id: attachment.id }) : undefined;
  const place = untracked(() => stored(subject)) ? {
    copyPath: () => copyFrom(() => storedPath(subject).then((text) => ({ text })), "path"),
    reveal: { label: desktopText("files.revealInFinder"), run: () => void reportAsync(fileAction(subject, "reveal")) },
  } : {};
  return (
    <ResultItems testID="sent-image" title={attachment.name} format="image" selected={() => ""} quoteText={picture ? () => attachment.name : undefined} materialize={read} image={read}
      enlarge={props.open} download={() => void downloadFile(subject)} {...place} />
  );
}

type FileItemsProps = FileProps & { open?: () => void };

function PlainFileItems(props: FileItemsProps) {
  const page = untracked(() => !props.dir && fileKind(props.subject) === "html");
  return (
    <>
      <If when={props.open}>
        {(open) => <MenuItem icon={page ? "web" : "file"} label={t("files.open")} testID="file-open" onSelect={() => open()()} />}
      </If>
      <If when={page}>
        <MenuItem icon="file" label={t("files.showSource")} testID="file-source" onSelect={() => openAssetPanel(props.subject, true)} />
      </If>
      <FilePlaceItems subject={props.subject} dir={props.dir} />
      <MenuSeparator />
      <FileUseItems subject={props.subject} dir={props.dir} />
    </>
  );
}

export function FileItems(props: FileItemsProps) {
  const host = ResultContext();
  const image = untracked(() => (host && props.subject.kind === "attachment" && fileKind(props.subject) === "image" ? props.subject : undefined));
  return (
    <If when={image} else={<PlainFileItems {...props} />}>
      {(subject) => <SentImageItems subject={subject()} open={props.open} />}
    </If>
  );
}

export function FileMenu(props: FileItemsProps & { trigger: JSX.Element; class?: string; failure?: FailureSlot }) {
  return (
    <ContextMenu class={props.class} trigger={props.trigger} failure={props.failure}>
      <FileItems subject={props.subject} dir={props.dir} open={props.open} />
    </ContextMenu>
  );
}

export function ChangedFileItems(props: { path: string; deleted: boolean; subject?: WorkspaceSubject; open: () => void }) {
  const { subject, deleted } = untracked(() => ({ subject: props.subject, deleted: props.deleted }));
  return (
    <If when={deleted ? undefined : subject} else={
      <>
        <If when={!deleted}>
          <MenuItem icon="external" label={t("pr.openOnGitHub")} testID="file-open-host" onSelect={() => props.open()} />
        </If>
        <CopyMenu entries={subject ? workspaceEntries(subject) : [{ what: "relativePath", text: () => props.path }]} />
      </>
    }>
      {(file) => <FileItems subject={file()} open={props.open} />}
    </If>
  );
}
