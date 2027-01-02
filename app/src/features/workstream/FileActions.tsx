import { untracked } from "nsh";
import { t } from "nsh/i18n";
import { formatStamp } from "../../i18n/format";
import { desktopText } from "../../i18n/locale";
import { confirmAndRun } from "../../shared/confirm";
import { reportAsync, reveal } from "../../shared/feedback";
import { isOnline, LOCAL } from "../../store/session";
import type { ThreadView, WorkstreamFileView } from "../../store/types";
import { moveFile, pinFile, removeFile } from "../../store/workstreams";
import type { FailureSlot } from "../../ui/failure";
import { InlineInput } from "../../ui/InlineInput";
import { Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../ui/Menu";
import { prefs } from "../settings/prefs";
import { sidebarNow } from "../sidebar/view";
import { downloadFile } from "../thread/openFile";
import { baseName } from "../thread/paths";
import { parentOf } from "./files";
import { fileItem } from "./items";
import { talkAbout } from "./talk";
import { projectFile } from "./viewer";

export const stamp = (at: number) => formatStamp(at, prefs().timeFormat, sidebarNow());

export type FileActed = { project: ThreadView; file: WorkstreamFileView; onRename?: (renaming: boolean) => void };

function removeAsked(project: ThreadView, file: WorkstreamFileView) {
  return confirmAndRun({
    title: file.folder ? t("files.project.removeFolder") : t("files.project.removeFile"),
    target: { icon: "folder", name: baseName(file.path) },
    body: file.folder ? t("files.project.removeFolderBody") : t("files.project.removeFileBody"),
    action: t("files.project.remove"),
    destructive: true,
    atOnce: true,
  }, () => removeFile(project, file.path));
}

export function FileMenuItems(props: FileActed) {
  const subject = () => projectFile(props.project, props.file.file);
  const online = () => isOnline(props.project.envId);
  const { single, local } = untracked(() => ({ single: !props.file.folder, local: props.project.envId === LOCAL }));
  return (
    <>
      <MenuItem icon={props.file.pinned ? "unpin" : "pin"} label={props.file.pinned ? t("thread.unpin") : t("thread.pin")} disabled={!online()} testID="project-file-pin"
        onSelect={() => void reportAsync(pinFile(props.project, props.file.path, !props.file.pinned))} />
      <If when={props.onRename}>{(rename) => <MenuItem icon="rename" label={t("more.rename")} disabled={!online()} testID="project-file-rename" onSelect={() => rename()(true)} />}</If>
      <If when={local}>
        <MenuItem icon="folder-open" label={desktopText("files.revealInFinder")} testID="project-file-reveal" onSelect={() => reveal(props.file.file)} />
      </If>
      <MenuSeparator />
      <If when={single}>
        <MenuItem icon="mention" label={t("files.addToChat")} testID="project-file-talk" onSelect={() => talkAbout(props.project, fileItem(props.file))} />
        <MenuItem icon="download" label={t("files.download")} testID="project-file-download" onSelect={() => void downloadFile(subject())} />
      </If>
      <MenuSeparator />
      <MenuItem icon="trash" destructive label={t("files.project.remove")} asks disabled={!online()} testID="project-file-remove" onSelect={() => void removeAsked(props.project, props.file)} />
    </>
  );
}

export function FileMore(props: FileActed & { failure: FailureSlot }) {
  return (
    <Menu label={t("files.more")} align="end" failure={props.failure}
      trigger={<MenuIconTrigger icon="more" variant="row" testID={`project-file-more-${props.file.path}`} />}>
      <FileMenuItems {...props} />
    </Menu>
  );
}

export function NameEditor(props: FileActed) {
  return (
    <InlineInput testID="project-file-name" value={baseName(props.file.path)} label={t("more.rename")} onDone={(value) => {
      props.onRename?.(false);
      const name = value?.trim();
      if (!name || name === baseName(props.file.path)) return;
      const folder = parentOf(props.file.path);
      void reportAsync(moveFile(props.project, props.file.path, folder ? `${folder}/${name}` : name));
    }} />
  );
}
