import { View } from "nsh";
import { t } from "nsh/i18n";
import { reportAsync } from "../../shared/feedback";
import { localOnline } from "../../store/session";
import { cancelProjectClone, retryProjectClone } from "../../store/threads";
import type { ProjectCloneStage, ProjectView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Txt } from "../../ui/Txt";
import { removeWorkspace } from "../sidebar/actions";

const stages: Record<ProjectCloneStage, () => string> = {
  connecting: () => t("clone.stage.connecting"),
  counting: () => t("clone.stage.counting"),
  receiving: () => t("clone.stage.receiving"),
  resolving: () => t("clone.stage.resolving"),
  checkout: () => t("clone.stage.checkout"),
};

export function pendingClone(project: ProjectView | null | undefined) {
  const clone = project?.cloneStatus;
  return clone?.phase === "done" ? undefined : clone ?? undefined;
}

export function CloneProgress(props: { project: ProjectView }) {
  const clone = () => pendingClone(props.project);
  const cancel = () => reportAsync(cancelProjectClone(props.project));
  const retry = () => reportAsync(retryProjectClone(props.project));
  return (
    <If when={clone()}>
      {(status) => (
        <View testID="clone-progress" class="gap-2 rounded-(--radius-card) bg-surface-1 px-3 py-2.5">
          <If when={status().phase === "running"} else={
            <>
              <Txt weight="medium" tone="warning">
                {status().phase === "cancelled"
                  ? t("clone.cancelled", { name: props.project.name })
                  : t("clone.failed", { name: props.project.name })}
              </Txt>
              <If when={status().errorDetail}>
                {(text) => <Txt size="small" tone="3">{text()}</Txt>}
              </If>
              <View class="flex-row gap-2">
                <Button testID="clone-remove" label={t("settings.workspace.remove")} disabled={!localOnline()} onPress={() => void removeWorkspace(props.project)} />
                <Button testID="clone-retry" label={t("new.worktree.retry")} disabled={!localOnline()} onPress={retry} />
              </View>
            </>
          }>
            <View class="flex-row items-center gap-2">
              <Txt weight="medium" grow>{t("clone.running", { name: props.project.name })}</Txt>
              <Button testID="clone-cancel" label={t("common.cancel")} disabled={!localOnline()} onPress={cancel} />
            </View>
            <View class="flex-row items-center gap-2">
              <Txt size="small" tone="3" grow>
                {status().stalled ? t("clone.stalled") : stages[status().stage]()}
              </Txt>
              <If when={status().percent != null}>
                <Txt size="small" tone="3">{String(status().percent) + "%"}</Txt>
              </If>
            </View>
            <If when={status().percent != null}>
              <View class="h-1 overflow-hidden rounded-full bg-surface-3">
                <View class="h-full rounded-full bg-fg-3" style={{ width: `${status().percent ?? 0}%` }} />
              </View>
            </If>
            <If when={!status().stalled && status().detail ? status().detail : undefined}>
              {(text) => <Txt size="small" tone="3">{text()}</Txt>}
            </If>
          </If>
        </View>
      )}
    </If>
  );
}
