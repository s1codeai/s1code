import { computed, View } from "nsh";
import { t } from "nsh/i18n";
import { Row, settingText } from "../rows";
import { formatStamp } from "../../../i18n/format";
import { archivedThreads, environmentOf, environments, projectOf, hasPermission, threadKey } from "../../../store/session";
import { restoreThread } from "../../../store/threads";
import type { ThreadView } from "../../../store/types";
import { VirtualRows } from "../../../ui/VirtualRows";
import { initialFocusIndex, targetRow } from "../navigation";
import { Button } from "../../../ui/Button";
import { IconButton } from "../../../ui/IconButton";
import { SettingGroup, SettingsHeader } from "../../../ui/Setting";
import { persist } from "../../../shared/feedback";
import { environmentName, threadTitle, workspaceName } from "../../../shared/names";
import { deleteWithConfirm } from "../../sidebar/actions";
import { prefs } from "../prefs";

const archivedEntry = (thread: ThreadView) => settingText("settings.archived.restore", {
  scope: threadKey(thread),
  context: thread.title,
  aliases: ["settings.archived.delete"],
  keywords: [thread.title],
});

const noArchived = settingText("settings.archived.none", { aliases: ["settings.archived.restore", "settings.archived.delete"] });

export function archivedRows() {
  const threads = archivedThreads();
  return threads.length ? threads.map(archivedEntry) : [noArchived];
}

function ArchivedRow(props: { thread: ThreadView }) {
  const meta = () => {
    const name = workspaceName(projectOf(props.thread));
    const when = formatStamp(props.thread.updatedAt, prefs().timeFormat);
    const place = environments().length > 1 ? environmentName(environmentOf(props.thread.envId)) : undefined;
    const where = [place, name].filter(Boolean).join(" · ");
    return where ? t("settings.archived.meta", { workspace: where, when }) : when;
  };
  return (
    <Row entry={archivedEntry(props.thread)} title={threadTitle(props.thread)} description={meta()} testID={`archived-${props.thread.threadId}`}>
      <Button
        variant="outline"
        label={t("settings.archived.restore")}
        disabled={!hasPermission(props.thread.envId, "operate")}
        onPress={() => persist(restoreThread(props.thread))}
        testID={`archived-${props.thread.threadId}-restore`}
      />
      <IconButton
        icon="trash"
        size={26}
        iconSize={14}
        label={t("settings.archived.delete")}
        disabled={!hasPermission(props.thread.envId, "operate")}
        onPress={() => void deleteWithConfirm(props.thread)}
        testID={`archived-${props.thread.threadId}-delete`}
      />
    </Row>
  );
}

export function ArchivedPage() {
  const list = computed(() => [...archivedThreads()].sort((a, b) => b.updatedAt - a.updatedAt));
  const initial = () => initialFocusIndex(list(), targetRow(), (thread) => archivedEntry(thread).id);
  return (
    <View testID="settings-page-archived">
      <SettingsHeader title={t("settings.page.archived")} description={t("settings.archivedHint")} />
      <SettingGroup>
        <If when={list().length > 0} else={<Row entry={noArchived} description={t("settings.archived.noneHint")} />}>
          <VirtualRows each={list()} keyExtractor={threadKey} estimatedItemSize={61} initialScrollIndex={initial()}>
            {(thread) => <ArchivedRow thread={thread()} />}
          </VirtualRows>
        </If>
      </SettingGroup>
    </View>
  );
}
