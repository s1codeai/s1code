import { View } from "nsh";
import { t } from "nsh/i18n";
import { Row, settingText } from "../rows";
import { formatStamp } from "../../../i18n/format";
import { archivedThreads, environmentOf, environments, projectOf, isOnline } from "../../../store/session";
import { restoreThread } from "../../../store/threads";
import type { ThreadView } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { IconButton } from "../../../ui/IconButton";
import { SettingGroup, SettingsHeader } from "../../../ui/Setting";
import { persist } from "../../../shared/feedback";
import { environmentName, threadTitle, workspaceName } from "../../../shared/names";
import { deleteWithConfirm } from "../../sidebar/actions";
import { prefs } from "../prefs";

const archivedEntry = (thread: ThreadView) => settingText("settings.archived.restore", {
  scope: thread.threadId,
  context: thread.title,
  aliases: ["settings.archived.delete"],
  keywords: [thread.title],
});

const noArchived = settingText("settings.archived.none", { aliases: ["settings.archived.restore", "settings.archived.delete"] });

export const archivedRows = () => archivedThreads().length ? archivedThreads().map(archivedEntry) : [noArchived];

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
        disabled={!isOnline(props.thread.envId)}
        onPress={() => persist(restoreThread(props.thread))}
        testID={`archived-${props.thread.threadId}-restore`}
      />
      <IconButton
        icon="trash"
        size={26}
        iconSize={14}
        label={t("settings.archived.delete")}
        disabled={!isOnline(props.thread.envId)}
        onPress={() => void deleteWithConfirm(props.thread)}
        testID={`archived-${props.thread.threadId}-delete`}
      />
    </Row>
  );
}

export function ArchivedPage() {
  const list = () => [...archivedThreads()].sort((a, b) => b.updatedAt - a.updatedAt);
  return (
    <View testID="settings-page-archived">
      <SettingsHeader title={t("settings.page.archived")} description={t("settings.archivedHint")} />
      <SettingGroup>
        <If when={list().length > 0} else={<Row entry={noArchived} description={t("settings.archived.noneHint")} />}>
          <Each of={list()} key={(thread) => thread.threadId}>
            {(thread) => <ArchivedRow thread={thread()} />}
          </Each>
        </If>
      </SettingGroup>
    </View>
  );
}
