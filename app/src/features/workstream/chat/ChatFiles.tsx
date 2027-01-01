import { computed, View } from "nsh";
import { t } from "nsh/i18n";
import type { ItemView, ThreadView, WorkstreamFileView } from "../../../store/types";
import { workstreamBook } from "../../../store/workstreams";
import { FileIcon } from "../../../ui/FileIcon";
import { IconButton } from "../../../ui/IconButton";
import { isNarrow } from "../../../ui/layout";
import { Pressable } from "../../../ui/Pressable";
import { itemFrame, messageRoom } from "../../../ui/styles";
import { Txt } from "../../../ui/Txt";
import { downloadFile } from "../../thread/openFile";
import { scopedTestId, ThreadScopeContext, type ThreadScope } from "../../thread/scope";
import { pictureKind } from "../files";
import { fileItem } from "../items";
import { ItemCard, shownName } from "../ItemCard";
import { projectOfThread } from "../openItem";
import { talkAbout } from "../talk";
import { projectFile, showInProject, showProjectFile } from "../viewer";
import { Beside, besideRoom, touch } from "./Beside";

type Shown = { item: ItemView; path: string; entry?: WorkstreamFileView; folded: boolean };

function savedIn(scope: ThreadScope): ItemView[] {
  return [...scope.itemIdsOfKind("projectFile"), ...scope.itemIdsOfKind("htmlRender")]
    .flatMap((id) => scope.item(id) ?? [])
    .sort((a, b) => a.createdAt - b.createdAt);
}

export function ChatFiles(props: { itemIds: string[] }) {
  const scope = ThreadScopeContext();
  const project = computed(() => projectOfThread(scope.threadId(), scope.envId() ?? ""));
  const book = workstreamBook(project);
  const entryOf = ({ savedFile }: ItemView) => {
    const { files } = book();
    if (!savedFile) return undefined;
    return files.find((file) => file.fileId && file.fileId === savedFile.fileId) ?? files.find((file) => file.path === savedFile.path);
  };
  const pathOf = (item: ItemView) => entryOf(item)?.path ?? item.savedFile?.path ?? "";
  const newest = computed(() => new Map(savedIn(scope).map((item) => [pathOf(item), item.itemId])));
  const shown = computed(() => props.itemIds.flatMap((id): Shown[] => {
    const item = scope.item(id);
    if (!item?.savedFile) return [];
    const path = pathOf(item);
    return [{ item, path, entry: entryOf(item), folded: (newest().get(path) ?? id) !== id }];
  }));
  const open = ({ item, path, entry }: Shown, inside: ThreadView) => {
    const { envId, threadId } = inside;
    if (entry) showProjectFile(inside, entry.file, entry.threadId);
    else if (item.htmlRender) showInProject(inside, { kind: "render", chat: { envId, threadId: scope.threadId() ?? threadId }, attachmentId: item.htmlRender.attachmentId, title: shownName(path) });
  };
  const kept = computed(() => shown().flatMap(({ entry }) => entry ?? []));
  const whole = computed(() => shown().filter((file) => !file.folded).length === 1);
  const wide = ({ path }: Shown) => whole() || (isNarrow() && !pictureKind(path));
  const first = () => props.itemIds[0] ?? "";
  const id = (name: string) => scopedTestId(scope, `chat-${name}`);
  return (
    <If when={project()}>
      {(inside) => (
        <View class="group w-full flex-row" style={{ paddingRight: besideRoom }} testID={id(`files-${first()}`)}>
          <View class={`relative ${messageRoom} w-full flex-row flex-wrap justify-between gap-y-2`} focusable={false} onPress={touch(first())}>
            <Each of={shown()} key={({ item }) => item.itemId}>
              {(file) => (
                <If when={!file().folded} else={<Folded path={file().path} testID={id(`older-${file().path}`)} onOpen={() => open(file(), inside())} />}>
                  <View style={{ width: wide(file()) ? "100%" : "49%" }}>
                    <ItemCard project={inside()} path={file().path} file={file().entry?.file} entry={file().entry} size={wide(file()) ? "chat" : "pair"}
                      missing={book().contentsLoaded && !file().entry && !file().item.htmlRender} testID={id(`file-${file().path}`)} onOpen={() => open(file(), inside())} />
                  </View>
                </If>
              )}
            </Each>
            <If when={kept().length > 0}>
              <Beside side="end" itemId={first()} testID={id(`file-tools-${first()}`)}>
                <IconButton icon="reply" label={t("workstream.lead.reply")} tip={{ placement: "top" }} testID={id("file-reply")} onPress={() => talkAbout(inside(), ...kept().map(fileItem))} />
                <IconButton icon="download" label={t("files.download")} tip={{ placement: "top" }} testID={id("file-download")}
                  onPress={() => { for (const file of kept()) void downloadFile(projectFile(inside(), file.file)); }} />
              </Beside>
            </If>
          </View>
        </View>
      )}
    </If>
  );
}

function Folded(props: { path: string; testID: string; onOpen: () => void }) {
  return (
    <View class="w-full items-start">
      <View class={`max-w-full overflow-hidden ${itemFrame}`}>
        <Pressable shape="item" label={shownName(props.path)} testID={props.testID} onPress={props.onOpen}>
          <View class="h-9 flex-row items-center gap-2 px-3">
            <FileIcon path={props.path} size={16} />
            <Txt lines={1} shrink>{shownName(props.path)}</Txt>
            <Txt size="small" tone="4" lines={1}>{t("workstream.file.newer")}</Txt>
          </View>
        </Pressable>
      </View>
    </View>
  );
}
