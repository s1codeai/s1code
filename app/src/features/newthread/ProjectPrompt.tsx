import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { failureText } from "../../shared/failures";
import { localOnline, settings } from "../../store/session";
import { cloneProject } from "../../store/threads";
import type { ActionResult } from "../../store/types";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { ListItem } from "../../ui/ListItem";
import { TextField } from "../../ui/TextField";
import { Txt } from "../../ui/Txt";
import { newChat } from "../sidebar/actions";
import { openCloneProject, pickProject, projectPrompt } from "./actions";

function remotePath(value: string): { host?: string; segments: string[] } {
  const text = value.trim();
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

function cloneLocation(url: string) {
  const { host, segments } = remotePath(url);
  const name = (segments.at(-1) ?? "").replace(/\.git$/, "");
  if (!name || name === "." || name === "..") return { name: "", path: "" };
  const base = settings().addProjectBaseDirectory.trim();
  const root = /^(?:~(?:\/|$)|\/|\.{1,2}\/)/.test(base) ? base : "~/" + base;
  const safeParts = safePathSegments(segments) && host && safePathSegments([host]);
  const folder = settings().ghqCloneLayout && safeParts ? [host, ...segments.slice(0, -1), name].join("/") : name;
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

export function ProjectPromptHost() {
  const remote = signal("");
  const override = signal<string | null>(null);
  const busy = signal(false);
  const error = signal<string | null>(null);
  const cloning = () => projectPrompt() === "clone";
  const suggestion = () => cloneLocation(remote());
  const destination = () => override() ?? suggestion().path;
  const ready = () => localOnline() && !busy() && !!remote().trim() && !!destination().trim();
  const clear = () => {
    remote.set("");
    override.set(null);
    error.set(null);
  };
  const close = () => {
    if (busy()) return;
    projectPrompt.set(null);
    clear();
  };
  const submit = async () => {
    if (!ready()) return;
    const path = destination().trim();
    const title = path.split("/").filter(Boolean).at(-1) ?? suggestion().name;
    busy.set(true);
    error.set(null);
    try {
      const result = await cloneProject(remote().trim(), path, title);
      if (!result.ok || !result.id) {
        error.set(cloneFailure(result));
        return;
      }
      busy.set(false);
      close();
      newChat(result.id);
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
      title={cloning() ? t("clone.title") : t("new.addProject")}
      closeLabel={t("common.close")}
      onOpen={clear}
      onOpenChange={(open) => { if (!open) close(); }}
      actions={
        <>
          <Button label={t("common.cancel")} disabled={busy()} onPress={close} />
          <If when={cloning()}>
            <Button testID="clone-submit" label={t("clone.submit")} variant="solid" disabled={!ready()} busy={busy()} onPress={() => void submit()} />
          </If>
        </>
      }
    >
      <If when={cloning()} else={
        <View class="gap-1">
          <ListItem testID="project-open-folder" icon="folder-open" label={t("new.openFolder")} onPress={() => {
            close();
            pickProject();
          }} />
          <ListItem testID="project-clone-option" icon="branch" label={t("clone.title")} onPress={openCloneProject} />
        </View>
      }>
        <View class="gap-3">
          <View class="gap-1">
            <Txt size="small" tone="3">{t("clone.url")}</Txt>
            <TextField testID="clone-url" label={t("clone.url")} placeholder={t("clone.urlPlaceholder")}
              value={remote()} width="full" autoFocus disabled={busy()} onEdit={(value) => {
                remote.set(value);
                error.set(null);
              }} />
          </View>
          <View class="gap-1">
            <Txt size="small" tone="3">{t("clone.destination")}</Txt>
            <TextField testID="clone-destination" label={t("clone.destination")} placeholder={t("clone.pathPlaceholder")}
              value={destination()} width="full" disabled={busy()} onEdit={(value) => {
                override.set(value);
                error.set(null);
              }} />
          </View>
          <If when={error()}>
            {(message) => <Txt testID="clone-error" size="small" tone="destructive">{message()}</Txt>}
          </If>
        </View>
      </If>
    </Dialog>
  );
}
