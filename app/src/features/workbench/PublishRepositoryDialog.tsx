import { openUrl, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../lib/reactive";
import { failureText } from "../../shared/failures";
import { shortPath } from "../../shared/names";
import { openSettings } from "../../shared/dialogs";
import { publishRepository, publishRepositoryPreview } from "../../store/workbench";
import type { CloneProtocol, FailureCode, PublishRepositoryView, RepositoryVisibility } from "../../store/types";
import { GitHubLogo } from "../../ui/AgentLogo";
import { Button } from "../../ui/Button";
import { ControlRow } from "../../ui/ControlRow";
import { Dialog, DialogField, DialogNotice } from "../../ui/Dialog";
import { Segmented } from "../../ui/Segmented";
import { TextField } from "../../ui/TextField";
import { Txt } from "../../ui/Txt";
import { errorStatus, StatusLine, type Status } from "../../ui/Status";
import { CopyButton } from "../../shared/CopyButton";
import { fieldFocus, fieldFrame, fieldJoin, valueFrame } from "../../ui/styles";
import { Skeleton, SkeletonBar, SkeletonIcon } from "../../ui/Skeleton";

type PublishTarget = { envId: string; cwd: string };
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
  const setup = () => {
    const state = readiness();
    return state.state === "setup" ? state.message : null;
  };
  const repositoryValid = () => {
    const [owner, ...name] = repository().trim().split("/");
    return Boolean(owner?.trim()) && Boolean(name.join("/").trim());
  };
  const openSetup = () => {
    props.onClose();
    openSettings("git");
  };
  const submit = task(async () => {
    const target = props.target;
    if (!target || !ready() || !repositoryValid() || !props.canPublish() || result()) return;
    error.set(null);
    const outcome = await publishRepository(target.envId, target.cwd, {
      repository: repository().trim(), visibility: visibility(), remoteName: remote().trim() || "origin", protocol: transport(),
    });
    props.onChange(target);
    if (props.target !== target) return;
    if (outcome.error) error.set(publishFailure(outcome.error, outcome.reason));
    if (outcome.status === "pushed" && !outcome.error) {
      props.onClose();
      return;
    }
    if (outcome.status || outcome.repositoryUrl) result.set(outcome);
  });
  const busy = () => submit.busy();
  const primary = () => {
    if (setup()) openSetup();
    else void submit();
  };
  let shown: PublishTarget | null = null;
  watch(() => props.target, (target) => {
    if (target === shown) return;
    shown = target;
    if (!target) return;
    repository.set("");
    visibility.set("private");
    transport.set("auto");
    remote.set("origin");
    advanced.set(false);
    error.set(null);
    result.set(null);
    void check();
  });
  const footerStatus = (): Status | null => {
    const failure = errorStatus(busy() ? null : error(), { testID: "publish-repository-error" });
    if (failure) return failure;
    const text = account();
    return text ? { tone: "neutral", text, testID: "publish-provider-github" } : null;
  };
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
  const resultDetail = () => {
    const outcome = result();
    if (outcome?.status === "pushed") return t("repository.publishedDetail", { branch: outcome.branch ?? "" });
    if (outcome?.status === "remoteAdded") return t("repository.remoteAdded");
    return outcome?.remoteName ? t("repository.pushFailed", { remote: outcome.remoteName }) : t("repository.remoteFailed");
  };
  return (
    <Dialog testID="publish-repository-dialog" open={!!props.target} title={result() ? t("repository.createdTitle") : t("repository.publish")}
      busy={busy()} sticky={result() !== null} dismissLabel={result() ? t("common.done") : t("common.cancel")}
      dismissTestID={result() ? "publish-repository-done" : undefined}
      onOpenChange={(open) => { if (!open) props.onClose(); }}
      onSubmit={result() ? undefined : primary}
      status={
        <If when={!result()}>
          <If when={readiness().state === "checking"} else={
            <StatusLine status={footerStatus()} leading={footerStatus()?.tone === "neutral" ? <GitHubLogo size={14} tone="3" /> : undefined} />
          }>
            <Skeleton class="h-4.5 flex-row items-center gap-1.5" label={t("repository.checkingAccount")} testID="publish-provider-loading">
              <SkeletonIcon />
              <SkeletonBar class="h-2 w-32" fill="soft" />
            </Skeleton>
          </If>
        </If>
      }
      actions={
        <>
          <If when={result() ? repositoryUrl() : null}>
            {(url) => <Button variant="outline" icon="external" label={t("repository.openPublished")} onPress={() => void openUrl(url())} />}
          </If>
          <If when={!result() && setup()}>
            <Button testID="publish-provider-setup" variant="solid" label={t("repository.openSetup")} keys="enter" onPress={openSetup} />
          </If>
          <If when={!result() && !setup()}>
            <Button testID="publish-repository-submit" label={busy() ? t("repository.publishingShort") : t("repository.publishSubmit")} labels={[t("repository.publishingShort"), t("repository.publishSubmit")]}
              variant="solid" keys={busy() ? undefined : "enter"} busy={busy()}
              disabled={busy() || !ready() || !repositoryValid() || !props.canPublish()} onPress={() => void submit()} />
          </If>
        </>
      }>
      <If when={!result()}>
        <DialogField label={t("repository.stepRepository")}>
          <View class={`min-w-0 flex-1 flex-row items-center overflow-hidden border-line-2 ${fieldFrame} ${fieldFocus}`}>
            <View class={`shrink-0 flex-row items-center self-stretch ${fieldJoin.lead}`}>
              <Txt size="code" tone="4">{t("repository.githubHost")}</Txt>
            </View>
            <View class={`min-w-0 flex-1 flex-row ${fieldJoin.rest}`}>
              <TextField testID="publish-repository-name" value={repository()} label={t("repository.stepRepository")}
                placeholder={t("repository.namePlaceholder")} width="full" variant="bare" mono disabled={busy()} autoFocus submitOnly
                onEdit={repository.set} onCommit={primary} />
            </View>
          </View>
        </DialogField>
        <DialogField label={t("repository.visibility")}>
          <Segmented<RepositoryVisibility> testID="publish-visibility" value={visibility()} label={t("repository.visibility")} disabled={busy()}
            options={(["private", "public"] as RepositoryVisibility[]).map((value) => ({
              value, label: visibilityNames[value](), icon: value === "private" ? "shield" as const : "web" as const, testID: `publish-visibility-${value}`,
            }))}
            onChange={visibility.set} />
          <Txt size="small" tone="3" lines={1} shrink>{visibilityHints[visibility()]()}</Txt>
        </DialogField>
        <If when={advanced()} else={
          <ControlRow height={28} place="pageStart">
            <Button testID="publish-advanced" icon="chevron-right"
              label={t("repository.advancedSummary", { remote: remote().trim() || "origin", protocol: protocolNames[transport()]() })}
              onPress={() => advanced.set(true)} />
          </ControlRow>
        }>
          <DialogField label={t("repository.remoteName")}>
            <TextField value={remote()} label={t("repository.remoteName")} placeholder={t("repository.remotePlaceholder")} width="full" mono
              disabled={busy()} submitOnly onEdit={remote.set} onCommit={primary} />
          </DialogField>
          <DialogField label={t("repository.protocol")}>
            <Segmented<CloneProtocol> testID="publish-protocol" value={transport()} label={t("repository.protocol")} disabled={busy()}
              options={(["auto", "ssh", "https"] as CloneProtocol[]).map((value) => ({ value, label: protocolNames[value](), testID: `publish-protocol-${value}` }))}
              onChange={transport.set} />
          </DialogField>
        </If>
        <If when={setup()}>
          {(message) => (
            <DialogNotice tone="neutral" testID="publish-provider-hint">
              <Txt size="small" tone="2">{message()}</Txt>
            </DialogNotice>
          )}
        </If>
      </If>
      <If when={result()}>
        <View class="gap-3" testID="publish-repository-result">
          <Txt tone="2">{resultDetail()}</Txt>
          <If when={result()?.repository?.nameWithOwner ?? result()?.remoteUrl}>
            {(name) => (
              <View class={`min-w-0 ${valueFrame}`}>
                <GitHubLogo size={16} tone="3" />
                <Txt size="code" grow lines={1} middle>{name()}</Txt>
                <If when={result()?.remoteUrl}>
                  {(url) => <CopyButton label={t("repository.copyRemoteUrl")} text={url} />}
                </If>
              </View>
            )}
          </If>
          <If when={pushCommand()}>
            {(command) => (
              <DialogNotice tone="neutral" title={t("repository.pushFromFolder", { path: shortPath(props.target?.cwd ?? "") })}>
                <Txt size="code">{command()}</Txt>
                <ControlRow height={24} place="messageStart" class="pt-1">
                  <CopyButton label={t("repository.copyPushCommand")} text={command} />
                </ControlRow>
              </DialogNotice>
            )}
          </If>
          <If when={error()}>
            {(text) => <Txt testID="publish-repository-error" size="small" tone="warning">{text()}</Txt>}
          </If>
        </View>
      </If>
    </Dialog>
  );
}
