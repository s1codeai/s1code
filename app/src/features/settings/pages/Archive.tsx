import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatAge, joinDots, joinSentences, tn } from "../../../i18n/format";
import { pending } from "../../../lib/timers";
import { confirmAndRun } from "../../../shared/confirm";
import { setSettingsOpen } from "../../../shared/dialogs";
import { reportAsync } from "../../../shared/feedback";
import { environmentName, groupMachines, groupName, threadTitle } from "../../../shared/names";
import { environmentOf, hasPermission, isScratch, LOCAL, NO_WORKSPACE, projectGroup, projectGroups, projectOf, settingsIn, threadKey, unanswered } from "../../../store/session";
import { saveChatRetention, supportsChatRetention } from "../../../store/settings";
import { putBack } from "../../../store/threads";
import type { ThreadView } from "../../../store/types";
import { IconButton } from "../../../ui/IconButton";
import { ContextMenu, MenuItem, MenuSeparator } from "../../../ui/Menu";
import { Select } from "../../../ui/Select";
import { SettingGroup, SettingRow, SettingRows, SettingsHeader } from "../../../ui/Setting";
import { softCard } from "../../../ui/styles";
import { SearchField } from "../../../ui/TextField";
import { Tip } from "../../../ui/Tip";
import { Txt } from "../../../ui/Txt";
import { VirtualRows } from "../../../ui/VirtualRows";
import { SkeletonRows } from "../../../ui/Skeleton";
import { ruleForEveryMachine } from "../../environments/everyMachine";
import { revealThread } from "../../shell/navigation";
import { deleteWithConfirm } from "../../sidebar/actions";
import { CopyTitleItem, DeleteItem } from "../../sidebar/threadItems";
import { RemoteMark } from "../../sidebar/ThreadRow";
import { archivedAt, finishedChats, isBeingRemoved } from "../../sidebar/view";
import { DaysRow, settingText, Target } from "../rows";

const rows = {
  after: settingText("settings.archive.after", { keywords: ["clean up", "retention", "清理"] }),
  delete: settingText("settings.archive.delete", { keywords: ["clean up", "disk", "database", "清理", "磁盘", "数据库"] }),
  list: settingText("settings.archive.list", { keywords: ["restore", "history", "恢复", "历史"] }),
};

export const archiveRows = () => Object.values(rows);

const DAY = 86_400_000;
const limits = ruleForEveryMachine(supportsChatRetention);
const archiveAfter = computed(() => limits.value((settings) => settings.archiveAfterDays));
const deleteAfter = computed(() => limits.value((settings) => settings.deleteAfterDays));
const archived = computed(() => finishedChats().archived);

function placeOf(thread: ThreadView): string | undefined {
  const project = projectOf(thread);
  return isScratch(project) ? NO_WORKSPACE : project && projectGroup(project)?.key;
}

function saveDeletion(days: number | null) {
  const machines = limits.machines();
  const save = () => limits.save((envId) => saveChatRetention(envId, { deleteAfterDays: days }), machines);
  const due = days === null ? 0 : archived().filter((thread) => machines.includes(thread.envId) && archivedAt(thread) <= Date.now() - days * DAY).length;
  if (days === null || due === 0) return save();
  return confirmAndRun({
    title: tn("settings.archive.confirm", due),
    body: joinSentences([tn("settings.archive.confirmBody", days), limits.note() ?? ""]),
    action: t("thread.delete"),
    destructive: true,
  }, save).then(() => undefined);
}

function open(thread: ThreadView) {
  setSettingsOpen(false);
  revealThread(thread);
}

function ArchivedRow(props: { thread: ThreadView; now: number }) {
  const id = () => props.thread.threadId;
  const operable = () => hasPermission(props.thread.envId, "operate");
  const machine = () => environmentName(environmentOf(props.thread.envId), props.thread.envId);
  const deletion = () => {
    const days = supportsChatRetention(props.thread.envId) ? settingsIn(props.thread.envId).deleteAfterDays : null;
    if (days == null) return [];
    const left = Math.ceil((archivedAt(props.thread) + days * DAY - props.now) / DAY);
    return [left > 0 ? tn("settings.archive.deletes", left) : t("settings.archive.deletesSoon")];
  };
  const when = () => t("settings.archive.at", { time: formatAge(archivedAt(props.thread), props.now, "ago") });
  const row = () => (
    <SettingRow testID={`archived-${id()}`} title={threadTitle(props.thread)}
      description={joinDots([groupName(projectOf(props.thread)), when(), ...deletion()])} onPress={() => open(props.thread)}>
      <If when={props.thread.envId !== LOCAL}>
        <View class="w-7 items-center" tooltip={<Tip label={machine()} placement="top" />}>
          <RemoteMark envIds={[props.thread.envId]} testID={`archived-env-${id()}`} />
        </View>
      </If>
      <IconButton icon="reply" label={t("thread.putBack")} testID={`archived-restore-${id()}`} disabled={!operable()}
        onPress={() => reportAsync(putBack(props.thread))} />
      <IconButton icon="trash" label={t("thread.delete")} testID={`archived-delete-${id()}`} disabled={!operable()} busy={isBeingRemoved(props.thread)}
        onPress={() => void deleteWithConfirm(props.thread)} />
    </SettingRow>
  );
  return (
    <ContextMenu trigger={row()}>
      <MenuItem icon="reply" label={t("thread.putBack")} testID="archived-menu-restore" disabled={!operable()} onSelect={() => reportAsync(putBack(props.thread))} />
      <CopyTitleItem thread={props.thread} />
      <MenuSeparator />
      <DeleteItem thread={props.thread} />
    </ContextMenu>
  );
}

export function ArchivePage() {
  const query = signal("");
  const chosen = signal("");
  const now = signal(Date.now());
  pending().every(60_000, () => now.set(Date.now()));
  const places = computed(() => {
    const held = new Set(archived().map(placeOf));
    const groups = projectGroups().filter(({ key }) => held.has(key));
    const named = groups.map((group) => ({
      value: group.key,
      label: group.name,
      detail: groups.some((other) => other !== group && other.name === group.name) ? groupMachines(group) : undefined,
    }));
    return held.has(NO_WORKSPACE) ? [...named, { value: NO_WORKSPACE, label: t("new.noWorkspace") }] : named;
  });
  const place = () => places().some(({ value }) => value === chosen()) ? chosen() : "";
  const found = computed(() => {
    const words = query().normalize("NFKC").toLowerCase().split(/\s+/).filter(Boolean);
    return archived().filter((thread) => {
      if (place() && placeOf(thread) !== place()) return false;
      const machine = thread.envId === LOCAL ? "" : environmentName(environmentOf(thread.envId), thread.envId);
      const text = `${threadTitle(thread)} ${groupName(projectOf(thread))} ${machine}`.normalize("NFKC").toLowerCase();
      return words.every((word) => text.includes(word));
    });
  });
  return (
    <View testID="settings-page-archive">
      <SettingsHeader title={t("settings.page.archive")} />
      <SettingGroup>
        <DaysRow entry={rows.after} testID="archive-after-days" days={[7, 14, 30, 60, 90]} value={archiveAfter().value} mixed={archiveAfter().mixed} disabled={!limits.writable()}
          description={limits.outdated() ? t("settings.needsMachineUpdate") : t("settings.archive.afterHint")}
          save={(archiveAfterDays) => limits.save((envId) => saveChatRetention(envId, { archiveAfterDays }))} />
        <DaysRow entry={rows.delete} testID="archive-delete-days" days={[30, 60, 90, 180, 365]} value={deleteAfter().value} mixed={deleteAfter().mixed} disabled={!limits.writable()}
          description={t("settings.archive.deleteHint")} save={saveDeletion} />
      </SettingGroup>
      <If when={limits.note()}>{(text) => <View class="px-3 pt-2"><Txt testID="archive-not-applied" size="small" tone="3">{text()}</Txt></View>}</If>
      <Target entry={rows.list} class="pt-6">
        <View class={`overflow-hidden ${softCard}`}>
          <View class="min-w-0 flex-row items-center gap-2 px-3 pb-1.5 pt-2.5">
            <SearchField testID="archive-search" value={query()} placeholder={t("settings.archive.search")} onChange={(value) => query.set(value)} />
            <If when={places().length > 1}>
              <Select testID="archive-workspace" label={t("sidebar.grouping.workspace")} value={place()} onChange={(value) => chosen.set(value)}
                options={[{ value: "", label: t("settings.archive.everyWorkspace") }, ...places()]} />
            </If>
          </View>
          <SettingRows>
            <If when={found().length > 0} else={
              <If when={!archived().length && unanswered()} else={<SettingRow title={archived().length > 0 ? t("search.empty") : t("settings.archive.none")} />}>
                <SkeletonRows look="setting" count={3} label={t("settings.page.archive")} testID="archive-loading" />
              </If>
            }>
              <VirtualRows each={found()} keyExtractor={threadKey} estimatedItemSize={61}>
                {(thread) => <ArchivedRow thread={thread()} now={now()} />}
              </VirtualRows>
            </If>
          </SettingRows>
        </View>
      </Target>
    </View>
  );
}
