import { openUrl, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../lib/reactive";
import { copyText } from "../../shared/feedback";
import { failureText } from "../../shared/failures";
import { shortPath } from "../../shared/names";
import { openSettings } from "../../shared/dialogs";
import { publishRepository, publishRepositoryPreview } from "../../store/workbench";
import type { CloneProtocol, FailureCode, PublishRepositoryView, RepositoryVisibility } from "../../store/types";
import { GitHubLogo } from "../../ui/AgentLogo";
import { Button } from "../../ui/Button";
import { ChoiceCard } from "../../ui/ChoiceCard";
import { Dialog, DialogField, DialogNotice } from "../../ui/Dialog";
import { Icon } from "../../ui/Icon";
import { ListItem } from "../../ui/ListItem";
import { Segmented } from "../../ui/Segmented";
import { Steps } from "../../ui/Steps";
import { TextField } from "../../ui/TextField";
import { MiddleTxt, Txt } from "../../ui/Txt";

type PublishTarget = { envId: string; cwd: string };
type Step = 0 | 1 | 2;
type Readiness =
  | { state: "checking" }
  | { state: "ready"; account: string; environmentVariable?: string | null }
  | { state: "setup"; message: string };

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

const visibilityHints: Record<RepositoryVisibility, () => string> = {
  private: () => t("repository.privateHint"),
  public: () => t("repository.publicHint"),
};

const protocolNames: Record<CloneProtocol, () => string> = {
  auto: () => t("repository.auto"),
  ssh: () => "SSH",
  https: () => "HTTPS",
};

function quoteGitArgument(value: string): string {
  return "'" + value.replaceAll("'", "'\"'\"'") + "'";
}

function folderName(cwd: string): string {
  return (cwd.split("/").filter(Boolean).at(-1) ?? "").replace(/[^\w.-]+/g, "-");
}

export function PublishRepositoryDialog(props: {
  target: PublishTarget | null;
  canPublish: () => boolean;
  onClose: () => void;
  onChange: (target: PublishTarget) => void;
}) {
  const step = signal<Step>(0);
  const readiness = signal<Readiness>({ state: "checking" });
  const repository = signal("");
  const visibility = signal<RepositoryVisibility>("private");
  const transport = signal<CloneProtocol>("auto");
  const remote = signal("origin");
  const advanced = signal(false);
  const error = signal<string | null>(null);
  const result = signal<PublishRepositoryView | null>(null);
  const check = task(async () => {
    const target = props.target;
    if (!target) return;
    readiness.set({ state: "checking" });
    const outcome = await publishRepositoryPreview(target.envId, folderName(target.cwd));
    if (props.target !== target) return;
    if (!outcome.account) {
      readiness.set({ state: "setup", message: publishFailure(outcome.error, outcome.reason) });
      return;
    }
    readiness.set({ state: "ready", account: outcome.account, environmentVariable: outcome.environmentVariable });
    if (!repository()) repository.set(`${outcome.account}/${folderName(target.cwd)}`);
  });
  const ready = () => readiness().state === "ready";
  const finished = () => Boolean(result()?.status || result()?.repositoryUrl);
  const repositoryValid = () => {
    const [owner, ...name] = repository().trim().split("/");
    return Boolean(owner?.trim()) && Boolean(name.join("/").trim());
  };
  const submit = task(async () => {
    const target = props.target;
    if (!target || !ready() || !repositoryValid() || !props.canPublish() || finished()) return;
    error.set(null);
    const outcome = await publishRepository(target.envId, target.cwd, {
      repository: repository().trim(), visibility: visibility(), remoteName: remote().trim() || "origin", protocol: transport(),
    });
    if (props.target === target) {
      if (outcome.status || outcome.repositoryUrl) {
        result.set(outcome);
        step.set(2);
      }
      if (outcome.error) error.set(publishFailure(outcome.error, outcome.reason));
    }
    props.onChange(target);
  });
  const busy = () => submit.busy();
  const close = () => { if (!busy()) props.onClose(); };
  let shown: PublishTarget | null = null;
  watch(() => props.target, (target) => {
    if (target === shown) return;
    shown = target;
    if (!target) return;
    step.set(0);
    repository.set("");
    visibility.set("private");
    transport.set("auto");
    remote.set("origin");
    advanced.set(false);
    error.set(null);
    result.set(null);
    void check();
  });
  const account = () => {
    const state = readiness();
    if (state.state !== "ready") return null;
    return state.environmentVariable
      ? t("repository.tokenAccount", { account: state.account, variable: state.environmentVariable })
      : t("repository.cliAccount", { account: state.account });
  };
  const repositoryUrl = () => result()?.repository?.url ?? result()?.repositoryUrl;
  const pushCommand = () => {
    const outcome = result();
    if (!outcome?.branch || !outcome.remoteName || outcome.status === "pushed") return null;
    const remoteArg = quoteGitArgument(outcome.remoteName);
    const refArg = quoteGitArgument(`refs/heads/${outcome.branch}`);
    return `git push --set-upstream -- ${remoteArg} ${refArg}`;
  };
  const resultTitle = () => {
    const outcome = result();
    if (outcome?.status === "pushed") return t("repository.publishedTitle");
    return t("repository.createdTitle");
  };
  const resultDetail = () => {
    const outcome = result();
    if (outcome?.status === "pushed") return t("repository.publishedDetail", { branch: outcome.branch ?? "" });
    if (outcome?.status === "remoteAdded") return t("repository.remoteAdded");
    return outcome?.remoteName ? t("repository.pushFailed", { remote: outcome.remoteName }) : t("repository.remoteFailed");
  };
  const steps = () => [
    { label: t("repository.stepProvider"), summary: t("repository.github") },
    { label: t("repository.stepRepository"), summary: result()?.repository?.nameWithOwner ?? null },
    { label: t("repository.stepSummary") },
  ];
  return (
    <Dialog testID="publish-repository-dialog" open={!!props.target} title={t("repository.publish")}
      description={t("repository.publishDescription")} size="wide" footer="bare"
      closeLabel={t("common.close")} onOpenChange={(open) => { if (!open) close(); }}
      onOpen={() => {}}
      header={
        <Steps testID="publish-steps" label={t("repository.publishSteps")} steps={steps()} current={step()}
          canOpen={(index) => step() !== 2 && index < step()} onOpen={(index) => step.set(index === 0 ? 0 : 1)} />
      }
      actions={
        <>
          <If when={step() === 2}>
            <Button testID="publish-repository-done" label={t("repository.done")} variant="solid" onPress={close} />
          </If>
          <If when={step() === 0}>
            <Button variant="outline" label={t("common.cancel")} onPress={close} />
            <Button testID="publish-repository-next" label={t("repository.next")} variant="solid"
              disabled={!ready()} onPress={() => step.set(1)} />
          </If>
          <If when={step() === 1}>
            <Button variant="outline" testID="publish-repository-back" label={t("repository.back")} disabled={busy()} onPress={() => step.set(0)} />
            <Button testID="publish-repository-submit" label={busy() ? t("repository.publishingShort") : t("repository.publishSubmit")}
              variant="solid" busy={busy()} disabled={busy() || !repositoryValid() || !props.canPublish()} onPress={() => void submit()} />
          </If>
        </>
      }>
      <If when={step() === 0}>
          <DialogField label={t("repository.stepProvider")}>
            <View class="flex-row gap-2">
              <ChoiceCard testID="publish-provider-github" label={t("repository.github")} selected={ready()} disabled={!ready()}
                description={readiness().state === "checking" ? t("repository.checkingAccount") : account() ?? undefined}
                leading={<GitHubLogo size={18} />}
                trailing={
                  <If when={readiness().state === "setup"}>
                    <Button testID="publish-provider-setup" variant="outline" label={t("repository.setupRequired")}
                      onPress={() => { props.onClose(); openSettings("source-control"); }} />
                  </If>
                }
                onPress={() => {}} />
              <View class="flex-1" />
            </View>
          </DialogField>
          <If when={readiness().state === "setup" ? (readiness() as { message: string }).message : null}>
            {(message) => <Txt size="small" tone="3" testID="publish-provider-hint">{message()}</Txt>}
          </If>
      </If>
      <If when={step() === 1}>
          <DialogField label={t("repository.stepRepository")}>
            <View class="min-w-0 flex-row items-center overflow-hidden rounded-lg border border-line-2 bg-raised">
              <View class="h-full shrink-0 flex-row items-center gap-1.5 self-stretch border-r border-line-2 bg-surface-1 px-2.5">
                <GitHubLogo size={14} tone="3" />
                <Txt size="code" tone="3">{t("repository.githubHost")}</Txt>
              </View>
              <View class="min-w-0 flex-1">
                <TextField testID="publish-repository-name" value={repository()} label={t("repository.stepRepository")}
                  placeholder={t("repository.namePlaceholder")} width="full" variant="bare" disabled={busy()} autoFocus
                  onEdit={repository.set} onCommit={() => void submit()} />
              </View>
            </View>
          </DialogField>
          <DialogField label={t("repository.visibility")}>
            <View class="flex-row gap-2" testID="publish-visibility">
              <Each of={["private", "public"] as RepositoryVisibility[]}>
                {(value) => (
                  <ChoiceCard testID={`publish-visibility-${value()}`} label={visibilityNames[value()]()} description={visibilityHints[value()]()}
                    leading={<Icon name={value() === "private" ? "shield" : "web"} size={16} tone="3" />}
                    selected={visibility() === value()} disabled={busy()} onPress={() => visibility.set(value())} />
                )}
              </Each>
            </View>
          </DialogField>
          <View class="gap-3">
            <ListItem testID="publish-advanced" icon={advanced() ? "chevron-down" : "chevron-right"} label={t("repository.advanced")}
              onPress={() => advanced.set(!advanced())} />
            <If when={advanced()}>
              <View class="flex-row gap-3">
                <View class="min-w-0 flex-1">
                  <DialogField label={t("repository.remoteName")}>
                    <TextField value={remote()} label={t("repository.remoteName")} placeholder={t("repository.remotePlaceholder")} width="full"
                      disabled={busy()} onEdit={remote.set} />
                  </DialogField>
                </View>
                <View class="min-w-0 flex-1">
                  <DialogField label={t("repository.protocol")}>
                    <Segmented<CloneProtocol> testID="publish-protocol" value={transport()} label={t("repository.protocol")} disabled={busy()}
                      options={(["auto", "ssh", "https"] as CloneProtocol[]).map((value) => ({ value, label: protocolNames[value](), testID: `publish-protocol-${value}` }))}
                      onChange={transport.set} />
                  </DialogField>
                </View>
              </View>
            </If>
          </View>
          <If when={busy()}>
            <DialogNotice tone="progress" testID="publish-repository-progress">
              <Txt size="small" tone="3">{t("repository.publishing")}</Txt>
            </DialogNotice>
          </If>
          <If when={!busy() ? error() : null}>
            {(text) => (
              <DialogNotice tone="error" title={t("repository.publishFailed")} testID="publish-repository-error">
                <Txt size="small" tone="destructive">{text()}</Txt>
              </DialogNotice>
            )}
          </If>
      </If>
      <If when={step() === 2}>
          <View class="gap-4" testID="publish-repository-result">
            <View class="items-center gap-2 py-1">
              <View class="size-8 items-center justify-center rounded-full"
                classList={{ "bg-success/15": !result()?.error, "bg-warning/15": !!result()?.error }}>
                <Icon name={result()?.error ? "alert-circle" : "check"} size={16} tone={result()?.error ? "warning" : "success"} />
              </View>
              <Txt weight="semibold">{resultTitle()}</Txt>
              <Txt size="small" tone="3">{resultDetail()}</Txt>
            </View>
            <If when={result()?.repository?.nameWithOwner ?? result()?.remoteUrl}>
              {(name) => (
                <View class="min-w-0 flex-row items-center gap-2 rounded-lg border border-line-1 bg-surface-1 px-3 py-2">
                  <GitHubLogo size={14} tone="3" />
                  <MiddleTxt size="code" grow value={name()} />
                  <If when={result()?.remoteUrl}>
                    {(url) => <Button icon="copy" label={t("repository.copyRemoteUrl")} onPress={() => copyText(url())} />}
                  </If>
                </View>
              )}
            </If>
            <If when={pushCommand()}>
              {(command) => (
                <DialogNotice tone="neutral" title={t("repository.pushFromFolder", { path: shortPath(props.target?.cwd ?? "") })}>
                  <Txt size="code">{command()}</Txt>
                  <View class="flex-row pt-1">
                    <Button icon="copy" label={t("repository.copyPushCommand")} onPress={() => copyText(command())} />
                  </View>
                </DialogNotice>
              )}
            </If>
            <If when={error()}>
              {(text) => <Txt testID="publish-repository-error" size="small" tone="warning">{text()}</Txt>}
            </If>
            <If when={repositoryUrl()}>
              {(url) => <Button variant="outline" icon="external" label={t("repository.openPublished")} onPress={() => void openUrl(url())} />}
            </If>
          </View>
      </If>
    </Dialog>
  );
}
