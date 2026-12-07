import { openUrl, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { task } from "../../lib/reactive";
import { failureText } from "../../shared/failures";
import { publishRepository } from "../../store/workbench";
import type { CloneProtocol, PublishRepositoryView, RepositoryVisibility } from "../../store/types";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { ListItem } from "../../ui/ListItem";
import { Select } from "../../ui/Select";
import { TextField } from "../../ui/TextField";
import { Txt } from "../../ui/Txt";

type PublishTarget = { envId: string; cwd: string };

function publishFailure(result: PublishRepositoryView): string {
  if (result.remoteName) return t("repository.pushFailed", { remote: result.remoteName });
  if (result.reason === "unauthenticated") return t("repository.signIn");
  if (result.reason === "invalid") return t("repository.createRejected");
  return failureText(result.error);
}

export function PublishRepositoryDialog(props: {
  target: PublishTarget | null;
  onClose: () => void;
  onChange: () => void;
}) {
  const name = signal("");
  const visibility = signal<RepositoryVisibility>("private");
  const transport = signal<CloneProtocol>("auto");
  const remote = signal("origin");
  const advanced = signal(false);
  const result = signal<PublishRepositoryView | null>(null);
  const submit = task(async () => {
    const target = props.target;
    if (!target || !name().trim()) return;
    const outcome = await publishRepository(target.envId, target.cwd, {
      repository: name().trim(), visibility: visibility(), remoteName: remote(), protocol: transport(),
    });
    result.set(outcome);
    props.onChange();
  });
  const completed = () => result()?.status != null;
  const remoteAdded = () => result()?.remoteName != null;
  const close = () => { if (!submit.busy()) props.onClose(); };
  return (
    <Dialog testID="publish-repository-dialog" open={!!props.target} title={t("repository.publish")}
      closeLabel={t("common.close")} onOpenChange={(open) => { if (!open) close(); }}
      onOpen={() => {
        name.set((props.target?.cwd.split("/").filter(Boolean).at(-1) ?? "").replace(/[^\w.-]+/g, "-"));
        visibility.set("private");
        transport.set("auto");
        remote.set("origin");
        advanced.set(false);
        result.set(null);
      }}
      actions={
        <>
          <Button label={remoteAdded() ? t("common.close") : t("common.cancel")} disabled={submit.busy()} onPress={close} />
          <If when={!remoteAdded()}>
            <Button testID="publish-repository-submit" label={t("repository.publishSubmit")} variant="solid"
              disabled={!name().trim() || submit.busy()} busy={submit.busy()} onPress={() => void submit()} />
          </If>
        </>
      }>
      <If when={completed()} else={
        <View class="gap-2.5">
          <Txt size="small" tone="3">{t("repository.publishHint")}</Txt>
          <View class="gap-1">
            <Txt size="small" tone="3">{t("repository.name")}</Txt>
            <TextField testID="publish-repository-name" value={name()} label={t("repository.name")}
              placeholder={t("repository.namePlaceholder")} width="full" disabled={submit.busy()} autoFocus onEdit={name.set} />
          </View>
          <View class="flex-row items-center justify-between gap-2">
            <Txt size="small" tone="3">{t("repository.visibility")}</Txt>
            <Select<RepositoryVisibility> testID="publish-visibility" value={visibility()} label={t("repository.visibility")}
              disabled={submit.busy()} options={[
                { value: "private", label: t("repository.private") }, { value: "public", label: t("repository.public") },
              ]} onChange={visibility.set} />
          </View>
          <ListItem icon={advanced() ? "chevron-down" : "chevron-right"} label={t("repository.advanced")}
            onPress={() => advanced.set(!advanced())} />
          <If when={advanced()}>
            <View class="gap-2">
              <Txt size="small" tone="3">{t("repository.remoteName")}</Txt>
              <TextField value={remote()} label={t("repository.remoteName")} placeholder={t("repository.remotePlaceholder")} width="full"
                disabled={submit.busy()} onEdit={remote.set} />
              <View class="flex-row items-center justify-between gap-2">
                <Txt size="small" tone="3">{t("repository.protocol")}</Txt>
                <Select<CloneProtocol> value={transport()} label={t("repository.protocol")} disabled={submit.busy()}
                  options={[{ value: "auto", label: t("repository.auto") }, { value: "ssh", label: "SSH" },
                    { value: "https", label: "HTTPS" }]} onChange={transport.set} />
              </View>
            </View>
          </If>
          <If when={result()?.error ? result() : null}>
            {(failed) => <Txt testID="publish-repository-error" size="small" tone="destructive">{publishFailure(failed())}</Txt>}
          </If>
        </View>
      }>
        <If when={result()?.repository}>
          {(repo) => <View class="gap-2" testID="publish-repository-result">
            <Txt>{result()?.status === "remoteAdded" ? t("repository.remoteAdded") : t("repository.published")}</Txt>
            <Button label={repo().nameWithOwner} onPress={() => void openUrl(repo().url)} />
          </View>}
        </If>
      </If>
    </Dialog>
  );
}
