import { platform, signal, View, type KeyEvent, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { failureText } from "../../shared/failures";
import { environmentOf, isOnline, LOCAL, projectKey, settingsIn, workspaces } from "../../store/session";
import { environmentName } from "../../shared/names";
import { githubAppAccess } from "../../store/settings";
import { cloneProject, createNamedProject, lookupSourceRepository } from "../../store/threads";
import type { ActionResult, ProjectView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Dialog, DialogField, DialogNotice } from "../../ui/Dialog";
import { Kbd } from "../../ui/Kbd";
import { ListItem } from "../../ui/ListItem";
import { TextField } from "../../ui/TextField";
import { Txt } from "../../ui/Txt";
import { showToast } from "../../ui/Toast";
import { newChat } from "../sidebar/actions";
import { pickProject, projectPrompt, projectPromptEnv } from "./actions";

function isRepositoryShorthand(value: string): boolean {
  const match = /^([\w.-]+)\/([\w.-]+)$/.exec(value);
  return match !== null && match.slice(1).every((part) => part !== "." && part !== "..");
}

function remotePath(value: string): { host?: string; segments: string[] } {
  const text = value.trim();
  if (platform.os === "windows" && /^(?:[a-z]:[\\/]|\\\\)/i.test(text)) {
    return { segments: text.split(/[\\/]/).filter(Boolean) };
  }
  if (isRepositoryShorthand(text)) return { host: "github.com", segments: text.split("/") };
  if (text.includes("://")) {
    try {
      const url = new URL(text);
      const path = decodeURIComponent(url.pathname);
      return { host: url.hostname || undefined, segments: path.split("/").filter(Boolean) };
    } catch {
      return { segments: [] };
    }
  }
  const scp = /^(?:[^@\s/]+@)?(\[[^\]]+\]|[^@/:\s]+):([^:].*)$/.exec(text);
  if (scp) return { host: scp[1], segments: (scp[2]?.split("?")[0] ?? "").split("/").filter(Boolean) };
  if (/^(?:\/|~\/|\.{1,2}\/)/.test(text)) return { segments: text.split("/").filter(Boolean) };
  return { segments: [] };
}

function cloneLocation(url: string, envId: string) {
  const { host, segments } = remotePath(url);
  const name = (segments.at(-1) ?? "").replace(/\.git$/, "");
  if (!name || name === "." || name === "..") return { name: "", path: "" };
  const settings = settingsIn(envId);
  const base = settings.addProjectBaseDirectory.trim();
  const directory = platform.os === "windows" ? base.replace(/\\/g, "/") : base;
  const absoluteDrivePath = platform.os === "windows" && /^[a-z]:\//i.test(directory);
  const root = absoluteDrivePath || /^(?:~(?:\/|$)|\/|\.{1,2}\/)/.test(directory) ? directory : "~/" + directory;
  const safeParts = safePathSegments(segments) && host && safePathSegments([host]);
  const folder = settings.ghqCloneLayout && safeParts ? [host, ...segments.slice(0, -1), name].join("/") : name;
  return { name, path: root.replace(/\/+$/, "") + "/" + folder };
}

function safePathSegments(segments: string[]): boolean {
  return segments.every((part) => part !== "." && part !== ".." && /^[\w.:[\]-]+$/.test(part));
}

function cloneFailure(result: ActionResult): string {
  if (result.detail === "invalid_clone_url") return t("clone.invalidUrl");
  if (result.detail === "clone_destination_not_empty") return t("clone.destinationNotEmpty");
  if (result.detail === "clone_destination_unavailable") return t("clone.destinationUnavailable");
  if (result.detail === "project_cloning") return t("clone.destinationBusy");
  return failureText(result.code);
}

function repositoryFailure(reason?: string | null) {
  if (reason === "not-found") return t("repository.notFound");
  if (reason === "unauthenticated") return t("repository.signIn");
  return t("repository.lookupFailed");
}

async function suggestAppAccess(target: { envId: string; owner: string; repository: string }) {
  if (await githubAppAccess(target.envId, target.repository) !== "notCovered") return;
  showToast(() => t("settings.githubApp.accessTitle", { owner: target.owner }),
    { detail: () => t("settings.githubApp.accessDetail", { repository: target.repository }) });
}

export function ProjectPromptHost() {
  const remote = signal("");
  const name = signal("");
  const override = signal<string | null>(null);
  const busy = signal(false);
  const error = signal<string | null>(null);
  const accessChecks = new Map<string, { envId: string; owner: string; repository: string }>();
  const afterClone = (projects: ProjectView[]) => {
    for (const project of projects) {
      const target = accessChecks.get(projectKey(project));
      const phase = project.cloneStatus?.phase;
      if (!target || !phase || phase === "running") continue;
      accessChecks.delete(projectKey(project));
      if (phase === "done") void suggestAppAccess(target);
    }
  };
  watch(workspaces, afterClone);
  const envId = () => projectPromptEnv();
  const cloning = () => projectPrompt() === "clone";
  const creating = () => projectPrompt() === "new";
  const plainTitle = () => {
    if (cloning()) return t("clone.title");
    if (creating()) return t("new.createProject");
    return t("new.addProject");
  };
  const title = () => envId() === LOCAL
    ? plainTitle()
    : t("new.promptOn", { title: plainTitle(), env: environmentName(environmentOf(envId()), envId()) });
  const choosing = () => projectPrompt() === "add";
  const openFolder = () => {
    const target = envId();
    close();
    pickProject(target);
  };
  const openClone = () => projectPrompt.set("clone");
  const openNew = () => projectPrompt.set("new");
  const choices: Record<string, () => void> = { o: () => openFolder(), c: openClone, n: openNew };
  const chooseByKey = (event: KeyEvent) => {
    if (!choosing() || event.repeat || event.modifiers.platform || event.modifiers.control || event.modifiers.alt) return;
    choices[event.key.toLowerCase()]?.();
  };
  let first: ViewRef | undefined;
  const suggestion = () => cloneLocation(remote(), envId());
  const destination = () => override() ?? suggestion().path;
  const ready = () => isOnline(envId()) && !busy() && (creating()
    ? !!name().trim() && Array.from(name().trim()).length <= 200
    : !!remote().trim() && !!destination().trim());
  const clear = () => {
    remote.set("");
    name.set("");
    override.set(null);
    error.set(null);
  };
  const close = () => {
    if (busy()) return;
    projectPrompt.set(null);
    clear();
  };
  const clone = async () => {
    const target = envId();
    let url = remote().trim();
    const chosen = override()?.trim() || null;
    let path = destination().trim();
    if (isRepositoryShorthand(url)) {
      const lookup = await lookupSourceRepository(target, url);
      if (!lookup.repository) {
        error.set(repositoryFailure(lookup.reason));
        return;
      }
      url = lookup.repository.sshUrl;
      path = chosen ?? cloneLocation(lookup.repository.url, target).path;
    }
    const title = path.split(platform.os === "windows" ? /[\\/]/ : "/").filter(Boolean).at(-1) ?? suggestion().name;
    const result = await cloneProject(target, url, path, title);
    if (!result.ok || !result.id) {
      error.set(cloneFailure(result));
      return;
    }
    const { host, segments: [owner, name, ...remaining] } = remotePath(url);
    if (host?.toLowerCase() === "github.com" && owner && name && !remaining.length) {
      accessChecks.set(`${target}/${result.id}`, { envId: target, owner, repository: owner + "/" + name.replace(/\.git$/, "") });
      afterClone(workspaces());
    }
    busy.set(false);
    close();
    newChat({ envId: target, projectId: result.id });
  };
  const create = async () => {
    const target = envId();
    const result = await createNamedProject(target, name().trim());
    if (!result.projectId) {
      error.set(failureText(result.error));
      return;
    }
    if (result.commitError) {
      const reason = result.commitReason;
      showToast(() => t("new.projectCommitFailed"), {
        tone: "error",
        detail: () => reason === "git_identity_missing" ? t("new.projectGitIdentity") : failureText(result.commitError),
      });
    }
    busy.set(false);
    close();
    newChat({ envId: target, projectId: result.projectId });
  };
  const submit = async () => {
    if (!ready()) return;
    busy.set(true);
    error.set(null);
    try {
      await (creating() ? create() : clone());
    } catch {
      error.set(failureText(null));
    } finally {
      busy.set(false);
    }
  };

  return (
    <Dialog
      testID="project-prompt"
      open={projectPrompt() !== null}
      title={title()}
      size={choosing() ? "small" : "default"}
      busy={busy()}
      dismissLabel={t("common.cancel")}
      onOpen={() => {
        clear();
        if (choosing()) first?.focus();
      }}
      onOpenChange={(open) => { if (!open) close(); }}
      onSubmit={() => void submit()}
      actions={
        <If when={cloning() || creating()}>
          <Button testID={cloning() ? "clone-submit" : "new-project-submit"} label={creating() ? t("new.createProjectSubmit") : t("clone.submit")}
            variant="solid" keys="enter" disabled={!ready()} busy={busy()} onPress={() => void submit()} />
        </If>
      }
    >
      <If when={choosing()}>
        <View class="-mx-2 gap-px" captureKeys={["o", "c", "n"]} onKeyDown={chooseByKey}>
          <ListItem testID="project-open-folder" icon="folder-open" label={t("new.openFolderOption")} buttonRef={(button) => { first = button; }}
            trailing={<Kbd keys="o" />} onPress={openFolder} />
          <ListItem testID="project-clone-option" icon="branch" label={t("clone.title")} trailing={<Kbd keys="c" />} onPress={openClone} />
          <ListItem testID="project-create-option" icon="workspace-add" label={t("new.createProject")} trailing={<Kbd keys="n" />} onPress={openNew} />
        </View>
      </If>
      <If when={creating()}>
        <DialogField label={t("new.projectName")}>
          <TextField testID="new-project-name" label={t("new.projectName")} placeholder={t("new.projectName")}
            value={name()} width="full" autoFocus disabled={busy()} submitOnly onEdit={(value) => {
              name.set(value);
              error.set(null);
            }} onCommit={() => void submit()} />
        </DialogField>
      </If>
      <If when={cloning()}>
        <DialogField label={t("clone.url")}>
          <TextField testID="clone-url" label={t("clone.url")} placeholder={t("clone.urlPlaceholder")}
            value={remote()} width="full" autoFocus submitOnly disabled={busy()} onEdit={(value) => {
              remote.set(value);
              error.set(null);
            }} onCommit={() => void submit()} />
        </DialogField>
        <DialogField label={t("clone.destination")}>
          <TextField testID="clone-destination" label={t("clone.destination")} placeholder={t("clone.pathPlaceholder")}
            value={destination()} width="full" mono submitOnly disabled={busy()} onEdit={(value) => {
              override.set(value);
              error.set(null);
            }} onCommit={() => void submit()} />
        </DialogField>
      </If>
      <If when={error()}>
        {(message) => (
          <DialogNotice tone="error" testID={cloning() ? "clone-error" : "new-project-error"}>
            <Txt size="small" tone="destructive">{message()}</Txt>
          </DialogNotice>
        )}
      </If>
    </Dialog>
  );
}
