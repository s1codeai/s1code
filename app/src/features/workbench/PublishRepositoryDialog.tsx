import { openUrl, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../lib/reactive";
import { copyText } from "../../shared/feedback";
import { failureText } from "../../shared/failures";
import { shortPath } from "../../shared/names";
import { publishRepository, publishRepositoryPreview } from "../../store/workbench";
import type { CloneProtocol, FailureCode, PublishRepositoryView, RepositoryVisibility } from "../../store/types";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { ListItem } from "../../ui/ListItem";
import { Select } from "../../ui/Select";
import { TextField } from "../../ui/TextField";
import { MiddleTxt, Txt } from "../../ui/Txt";

type PublishTarget = { envId: string; cwd: string };
type PublishPlan = { destination: string; account: string; environmentVariable?: string | null };

function publishFailure(error: FailureCode | null | undefined, reason: string | null | undefined): string {
  if (reason === "unauthenticated" || reason === "missing-tool") return t("repository.personalSignIn");
  if (reason === "authentication_failed") return t("git.action.error.authentication");
  if (reason === "host_key_unverified") return t("git.action.error.hostKey");
  if (reason === "invalid") return t("repository.createRejected");
  return failureText(error);
}

const visibilityNames: Record<RepositoryVisibility, () => string> = {
  private: () => t("repository.private"),
  public: () => t("repository.public"),
};

const protocolNames: Record<CloneProtocol, () => string> = {
  auto: () => t("repository.auto"),
  ssh: () => "SSH",
  https: () => "HTTPS",
};

function quoteGitArgument(value: string): string {
  return "'" + value.replaceAll("'", "'\"'\"'") + "'";
}

function SummaryLine(props: { label: string; value: string; testID?: string }) {
  return (
    <View class="min-w-0 flex-row items-center gap-2">
      <Txt size="small" tone="3">{props.label}</Txt>
      <MiddleTxt size="small" tone="2" weight="medium" grow testID={props.testID} value={props.value} />
    </View>
  );
}

export function PublishRepositoryDialog(props: {
  target: PublishTarget | null;
  canPublish: () => boolean;
  onClose: () => void;
  onChange: (target: PublishTarget) => void;
}) {
  const name = signal("");
  const visibility = signal<RepositoryVisibility>("private");
  const transport = signal<CloneProtocol>("auto");
  const remote = signal("origin");
  const advanced = signal(false);
  const plan = signal<PublishPlan | null>(null);
  const error = signal<string | null>(null);
  const result = signal<PublishRepositoryView | null>(null);
  const preview = task(async () => {
    const target = props.target;
    if (!target || !props.canPublish() || !name().trim()) return;
    error.set(null);
    const outcome = await publishRepositoryPreview(target.envId, name().trim());
    if (props.target !== target) return;
    if (outcome.destination && outcome.account) {
      plan.set({ destination: outcome.destination, account: outcome.account, environmentVariable: outcome.environmentVariable });
    } else {
      error.set(publishFailure(outcome.error, outcome.reason));
    }
  });
  const finished = () => Boolean(result()?.status || result()?.repositoryUrl);
  const submit = task(async () => {
    const target = props.target;
    const confirmed = plan();
    if (!target || !confirmed || !props.canPublish() || finished()) return;
    error.set(null);
    const outcome = await publishRepository(target.envId, target.cwd, {
      repository: confirmed.destination, visibility: visibility(), remoteName: remote().trim() || "origin", protocol: transport(),
    });
    if (props.target === target) {
      result.set(outcome);
      if (outcome.error) error.set(publishFailure(outcome.error, outcome.reason));
    }
    props.onChange(target);
  });
  const busy = () => preview.busy() || submit.busy();
  const close = () => { if (!busy()) props.onClose(); };
  const back = () => {
    plan.set(null);
    error.set(null);
    result.set(null);
  };
  let shown: PublishTarget | null = null;
  watch(() => props.target, (target) => {
    if (target === shown) return;
    shown = target;
    if (!target) return;
    name.set((target.cwd.split("/").filter(Boolean).at(-1) ?? "").replace(/[^\w.-]+/g, "-"));
    visibility.set("private");
    transport.set("auto");
    remote.set("origin");
    advanced.set(false);
    back();
  });
  const repositoryUrl = () => result()?.repository?.url ?? result()?.repositoryUrl;
  const pushCommand = () => {
    const outcome = result();
    if (!outcome?.branch || !outcome.remoteName || outcome.status === "pushed") return null;
    const remoteArg = quoteGitArgument(outcome.remoteName);
    const refArg = quoteGitArgument(`refs/heads/${outcome.branch}`);
    return `git push --set-upstream -- ${remoteArg} ${refArg}`;
  };
  const outcomeText = () => {
    const outcome = result();
    if (outcome?.status === "pushed") return t("repository.published");
    if (outcome?.status === "remoteAdded") return t("repository.remoteAdded");
    return outcome?.remoteName ? t("repository.pushFailed", { remote: outcome.remoteName }) : t("repository.remoteFailed");
  };
  return (
    <Dialog testID="publish-repository-dialog" open={!!props.target} title={t("repository.publish")}
      closeLabel={t("common.close")} onOpenChange={(open) => { if (!open) close(); }}
      onOpen={() => {}}
      actions={
        <If when={finished()} else={
          <>
            <Button label={t("common.cancel")} disabled={busy()} onPress={close} />
            <If when={plan()} else={
              <Button testID="publish-repository-review" label={t("repository.reviewPublish")} variant="solid" busy={busy()}
                disabled={!name().trim() || busy() || !props.canPublish()} onPress={() => void preview()} />
            }>
              <Button testID="publish-repository-back" label={t("repository.back")} disabled={busy()} onPress={back} />
              <Button testID="publish-repository-submit" label={t("repository.publishSubmit")} variant="solid" busy={busy()}
                disabled={busy() || !props.canPublish()} onPress={() => void submit()} />
            </If>
          </>
        }>
          <Button label={t("common.close")} variant="solid" onPress={close} />
        </If>
      }>
      <If when={finished()} else={
        <If when={plan()} else={
          <View class="gap-2.5">
            <Txt size="small" tone="3">{t("repository.publishHint")}</Txt>
            <View class="gap-1">
              <Txt size="small" tone="3">{t("repository.name")}</Txt>
              <TextField testID="publish-repository-name" value={name()} label={t("repository.name")}
                placeholder={t("repository.namePlaceholder")} width="full" disabled={busy()} autoFocus onEdit={name.set} />
            </View>
            <View class="flex-row items-center justify-between gap-2">
              <Txt size="small" tone="3">{t("repository.visibility")}</Txt>
              <Select<RepositoryVisibility> testID="publish-visibility" value={visibility()} label={t("repository.visibility")}
                disabled={busy()} options={[
                  { value: "private", label: visibilityNames.private() }, { value: "public", label: visibilityNames.public() },
                ]} onChange={visibility.set} />
            </View>
            <ListItem icon={advanced() ? "chevron-down" : "chevron-right"} label={t("repository.advanced")}
              onPress={() => advanced.set(!advanced())} />
            <If when={advanced()}>
              <View class="gap-2">
                <Txt size="small" tone="3">{t("repository.remoteName")}</Txt>
                <TextField value={remote()} label={t("repository.remoteName")} placeholder={t("repository.remotePlaceholder")} width="full"
                  disabled={busy()} onEdit={remote.set} />
                <View class="flex-row items-center justify-between gap-2">
                  <Txt size="small" tone="3">{t("repository.protocol")}</Txt>
                  <Select<CloneProtocol> value={transport()} label={t("repository.protocol")} disabled={busy()}
                    options={[{ value: "auto", label: protocolNames.auto() }, { value: "ssh", label: protocolNames.ssh() },
                      { value: "https", label: protocolNames.https() }]} onChange={transport.set} />
                </View>
              </View>
            </If>
          </View>
        }>
          {(confirmed) => (
            <View testID="publish-repository-summary" class="gap-2">
              <Txt weight="medium">{t("repository.reviewPublish")}</Txt>
              <View class="gap-1.5 rounded-lg border border-line-1 bg-surface-1 p-2.5">
                <SummaryLine label={t("repository.destination")} value={confirmed().destination} testID="publish-repository-destination" />
                <SummaryLine label={t("repository.credentials")} value={confirmed().environmentVariable
                  ? t("repository.tokenAccount", { account: confirmed().account, variable: confirmed().environmentVariable ?? "" })
                  : t("repository.cliAccount", { account: confirmed().account })} />
                <SummaryLine label={t("repository.visibility")} value={visibilityNames[visibility()]()} />
                <SummaryLine label={t("repository.remoteName")} value={remote().trim() || "origin"} />
                <SummaryLine label={t("repository.protocol")} value={protocolNames[transport()]()} />
                <MiddleTxt size="small" tone="3" value={shortPath(props.target?.cwd ?? "")} />
              </View>
              <Txt size="small" tone="3">{t("repository.publishSummaryHint")}</Txt>
            </View>
          )}
        </If>
      }>
        <View class="gap-2" testID="publish-repository-result">
          <Txt tone={result()?.error ? "warning" : "success"}>{outcomeText()}</Txt>
          <If when={result()?.remoteUrl}>
            {(url) => <MiddleTxt size="code" value={url()} />}
          </If>
          <If when={pushCommand()}>
            {(command) => (
              <View class="gap-1.5 rounded-lg border border-line-1 bg-surface-1 p-2">
                <Txt size="small" tone="3">{t("repository.pushFromFolder", { path: shortPath(props.target?.cwd ?? "") })}</Txt>
                <Txt size="code">{command()}</Txt>
                <Button icon="copy" label={t("repository.copyPushCommand")} onPress={() => copyText(command())} />
              </View>
            )}
          </If>
          <View class="flex-row flex-wrap gap-1">
            <If when={repositoryUrl()}>
              {(url) => <Button icon="external" label={t("repository.openPublished")} onPress={() => void openUrl(url())} />}
            </If>
            <If when={result()?.remoteUrl}>
              {(url) => <Button icon="copy" label={t("repository.copyRemoteUrl")} onPress={() => copyText(url())} />}
            </If>
          </View>
        </View>
      </If>
      <If when={error()}>
        {(text) => <Txt testID="publish-repository-error" size="small" tone="destructive">{text()}</Txt>}
      </If>
    </Dialog>
  );
}
