import { View } from "nsh";
import { t } from "nsh/i18n";
import { formatStamp } from "../../../i18n/format";
import { archivedThreads, deleteThread, projects, restoreThread, source, type ThreadView } from "../../../store/client";
import { Button } from "../../../ui/Button";
import { IconButton } from "../../../ui/IconButton";
import { SettingCard, SettingRow, SettingsHeader } from "../../../ui/Setting";
import { confirmIf } from "../../shell/confirm";
import { persist } from "../common";
import { prefs } from "../prefs";

function workspaceName(thread: ThreadView): string {
  return projects().find((project) => project.projectId === thread.projectId)?.name ?? "";
}

function ArchivedRow(props: { thread: ThreadView }) {
  const live = () => source() === "live";
  const remove = async () => {
    const ok = await confirmIf(prefs().confirmDelete, {
      title: t("settings.archived.deleteTitle"),
      body: t("settings.archived.deleteBody", { title: props.thread.title || t("thread.untitled") }),
      action: t("settings.archived.delete"),
      destructive: true,
    });
    if (ok) persist(deleteThread(props.thread));
  };
  const meta = () => {
    const name = workspaceName(props.thread);
    const when = formatStamp(props.thread.updatedAt, prefs().timeFormat);
    return name ? t("settings.archived.meta", { workspace: name, when }) : when;
  };
  return (
    <SettingRow title={props.thread.title || t("thread.untitled")} description={meta()} testID={`archived-${props.thread.threadId}`}>
      <Button
        variant="outline"
        label={t("settings.archived.restore")}
        disabled={!live()}
        onPress={() => persist(restoreThread(props.thread))}
        testID={`archived-${props.thread.threadId}-restore`}
      />
      <IconButton
        icon="trash"
        size={26}
        iconSize={14}
        label={t("settings.archived.delete")}
        disabled={!live()}
        onPress={() => void remove()}
        testID={`archived-${props.thread.threadId}-delete`}
      />
    </SettingRow>
  );
}

export function ArchivedPage() {
  const list = () => [...archivedThreads()].sort((a, b) => b.updatedAt - a.updatedAt);
  return (
    <View testID="settings-page-archived">
      <SettingsHeader title={t("settings.page.archived")} description={t("settings.archivedHint")} />
      <View class="pt-6">
        <SettingCard>
          <If when={list().length > 0} else={<SettingRow title={t("settings.archived.none")} description={t("settings.archived.noneHint")} />}>
            <Each of={list()} key={(thread) => thread.threadId}>
              {(thread) => <ArchivedRow thread={thread()} />}
            </Each>
          </If>
        </SettingCard>
      </View>
    </View>
  );
}
