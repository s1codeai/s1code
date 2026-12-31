import { resource, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { inTurn } from "../../lib/reactive";
import { formatStamp, joinDots, tn } from "../../i18n/format";
import { failureText } from "../../shared/failures";
import { reportAsync } from "../../shared/feedback";
import { isOnline, threadKey } from "../../store/session";
import type { ThreadView, WorkstreamMemoryView, WorkstreamNoteView } from "../../store/types";
import { readMemory, remember, removeMemory, undoNote, updateWorkstream, workstreamBook, writeMemory } from "../../store/workstreams";
import { Button } from "../../ui/Button";
import { FileIcon } from "../../ui/FileIcon";
import { IconButton } from "../../ui/IconButton";
import { ListItem } from "../../ui/ListItem";
import { PanelBar, PanelNote } from "../../ui/PanelBar";
import { SettingRow, SettingRows } from "../../ui/Setting";
import { SkeletonBar } from "../../ui/Skeleton";
import { Switch } from "../../ui/Switch";
import { Txt } from "../../ui/Txt";
import { prefs } from "../settings/prefs";
import { sidebarNow } from "../sidebar/view";
import { SayBox, Waiting } from "./parts";
import { PageScroll, TextPage } from "./SettingsPages";

const INDEX = "MEMORY.md";

function MemoryFile(props: { project: ThreadView; name: string; removable: boolean; onBack: () => void }) {
  const online = () => isOnline(props.project.envId);
  const read = resource(() => props.name, (name) => readMemory(props.project, name));
  const saved = signal<string | null>(null);
  const before = () => saved() ?? read()?.text ?? "";
  const save = (text: string) => inTurn(`memory ${threadKey(props.project)} ${props.name}`, async () => {
    const result = await writeMemory(props.project, props.name, before(), text);
    if (result.ok) saved.set(text);
    return result;
  });
  return (
    <View class="min-h-0 flex-1" testID="project-memory-file">
      <PanelBar height={24}>
        <IconButton icon="chevron-left" label={t("workstream.page.memory")} tip testID="project-memory-back" onPress={props.onBack} />
        <View class="min-w-0 flex-1 pl-1"><Txt lines={1}>{props.name}</Txt></View>
        <If when={props.removable}>
          <IconButton icon="trash" label={t("workstream.removeMemory")} tip disabled={!online()} testID="project-memory-remove" onPress={() => {
            props.onBack();
            void reportAsync(removeMemory(props.project, props.name));
          }} />
        </If>
      </PanelBar>
      <If when={read()} else={<SkeletonBar class="m-5 h-3 w-40" />}>
        {(result) => (
          <If when={result().text != null} else={<PanelNote text={failureText(result().error)} />}>
            <TextPage file={props.name} text={before()} label={props.name} placeholder="" disabled={!online()} testID="project-memory-text" onCommit={save} />
          </If>
        )}
      </If>
    </View>
  );
}

function FileRows(props: { label: string; files: WorkstreamMemoryView[]; onOpen: (name: string) => void }) {
  return (
    <View class="px-1 pt-3">
      <View class="px-2 pb-1"><Txt size="small" tone="3">{props.label}</Txt></View>
      <Each of={props.files} key={(file) => file.name}>
        {(file) => <ListItem label={file().name} tone="1" leading={<FileIcon path={file().name} size={16} />} testID={`project-memory-${file().name}`}
          trailingLabel={<Txt size="small" tone="4" tabular>{tn("workstream.memoryLines", file().lines)}</Txt>} onPress={() => props.onOpen(file().name)} />}
      </Each>
    </View>
  );
}

function NoteRow(props: { project: ThreadView; note: WorkstreamNoteView }) {
  const source = () => {
    if (props.note.byUser) return t("files.project.byYou");
    return props.note.threadTitle ? t("thread.quoted", { title: props.note.threadTitle }) : "";
  };
  return (
    <SettingRow title={props.note.text} top dense testID={`project-note-${props.note.id}`} editor={<Txt lines={3}>{props.note.text}</Txt>}
      description={joinDots([source(), formatStamp(props.note.at, prefs().timeFormat, sidebarNow())].filter(Boolean))}>
      <Button label={t("workstream.undoNote")} disabled={props.note.unsaved || !isOnline(props.project.envId)} testID={`project-note-undo-${props.note.id}`} onPress={() => void reportAsync(undoNote(props.project, props.note.id))} />
    </SettingRow>
  );
}

export function MemoryPage(props: { project: ThreadView }) {
  const book = workstreamBook(() => props.project);
  const open = signal<string | null>(null);
  const online = () => isOnline(props.project.envId);
  const index = () => book().memory.filter((file) => file.name === INDEX);
  const topics = () => book().memory.filter((file) => file.name !== INDEX);
  return (
    <If when={open()} else={
      <Waiting loaded={book().contentsLoaded} error={book().error}>
        <View class="min-h-0 flex-1" testID="project-memory">
          <PageScroll>
            <SettingRows>
              <SettingRow title={t("workstream.autoMemory")} description={t("workstream.autoMemoryHint")}>
                <Switch checked={props.project.workstream?.autoMemory === true} label={t("workstream.autoMemory")} disabled={!online()} testID="project-auto-memory"
                  onChange={(autoMemory) => void reportAsync(updateWorkstream(props.project, { autoMemory }))} />
              </SettingRow>
            </SettingRows>
            <If when={index().length > 0} else={<View class="px-3 pt-3"><Txt tone="3">{t("workstream.noMemory")}</Txt></View>}>
              <FileRows label={t("workstream.memoryAlways")} files={index()} onOpen={(name) => open.set(name)} />
            </If>
            <If when={topics().length > 0}><FileRows label={t("workstream.memoryWhenNeeded")} files={topics()} onOpen={(name) => open.set(name)} /></If>
            <If when={book().notes.length > 0}>
              <View class="px-3 pb-1 pt-4"><Txt size="small" tone="3">{t("workstream.memoryRecent")}</Txt></View>
              <SettingRows><Each of={book().notes} key={(note) => note.id}>{(note) => <NoteRow project={props.project} note={note()} />}</Each></SettingRows>
            </If>
          </PageScroll>
          <View class="shrink-0 border-t border-line-1 px-3 py-2.5">
            <SayBox placeholder={t("workstream.rememberPlaceholder")} label={t("workstream.remember")} disabled={!online()} testID="project-remember" onSend={(text) => remember(props.project, text)} />
          </View>
        </View>
      </Waiting>
    }>
      {(name) => <MemoryFile project={props.project} name={name()} removable={name() !== INDEX} onBack={() => open.set(null)} />}
    </If>
  );
}
