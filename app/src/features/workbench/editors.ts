import { openUrl, platform, signal } from "nsh";
import { t } from "nsh/i18n";
import { desktopText } from "../../i18n/locale";
import { persisted } from "../../lib/persisted";
import { task } from "../../lib/reactive";
import type { ThreadView, EditorKind, EditorView } from "../../store/types";
import { editorList, editorOpen } from "../../store/workbench";
import { reportAsync, reveal } from "../../shared/feedback";
import { absolutePath, environmentOf, LOCAL, localOnline, rootOf } from "../../store/session";

const editorLabels: Record<EditorKind, () => string> = {
  cursor: () => t("editor.cursor"),
  vscode: () => t("editor.vscode"),
  zed: () => t("editor.zed"),
  windsurf: () => t("editor.windsurf"),
  xcode: () => t("editor.xcode"),
  sublime: () => t("editor.sublime"),
  intellij: () => t("editor.intellij"),
  finder: () => desktopText("editor.finder"),
  terminal: () => t("editor.terminal"),
};

function isEditorKind(raw: string): raw is EditorKind {
  return Object.hasOwn(editorLabels, raw);
}

const list = signal<EditorView[] | null>(null);
const unavailable = signal(false);
const preferred = persisted<EditorKind | null>("preferred-editor", null, {
  parse: (raw) => (isEditorKind(raw) ? raw : undefined),
  format: (kind) => kind ?? "",
});

export const loadEditors = task(async () => {
  if (list() !== null || !localOnline()) return;
  unavailable.set(false);
  await editorList(LOCAL)
    .then((editors) => list.set(editors.editors))
    .catch(() => unavailable.set(true));
});

export const editorsLoading = () => list() === null && localOnline() && !unavailable();

export function editorLabel(kind: EditorKind): string {
  return editorLabels[kind]();
}

const shortLabels: Partial<Record<EditorKind, () => string>> = {
  sublime: () => t("editor.sublimeShort"),
  intellij: () => t("editor.intellijShort"),
};

export function editorShortLabel(kind: EditorKind): string {
  return (shortLabels[kind] ?? editorLabels[kind])();
}

export function editorChoices(): EditorView[] {
  return (list() ?? []).filter((editor) => editor.kind !== "terminal" && editor.kind !== "finder");
}

export function preferredEditor(): EditorView | undefined {
  const choices = editorChoices();
  return choices.find((editor) => editor.kind === preferred()) ?? choices[0];
}

export const opensLocally = (thread: Pick<ThreadView, "envId"> | undefined) => thread?.envId === LOCAL;

type RemoteScheme = { kind: "vscode"; scheme: string } | { kind: "zed" } | { kind: "jetbrains"; product: string };

const remoteSchemes: Record<EditorKind, RemoteScheme | null> = {
  cursor: { kind: "vscode", scheme: "cursor" },
  vscode: { kind: "vscode", scheme: "vscode" },
  zed: { kind: "zed" },
  intellij: { kind: "jetbrains", product: "IU" },
  windsurf: null,
  xcode: null,
  sublime: null,
  finder: null,
  terminal: null,
};

type SshHost = { host: string; username?: string };

function sshHost(envId: string): SshHost | undefined {
  const env = environmentOf(envId);
  const alias = env?.sshAlias?.trim();
  if (alias) {
    const at = alias.lastIndexOf("@");
    return at === -1 ? { host: alias } : { host: alias.slice(at + 1), username: alias.slice(0, at) };
  }
  const advertised = env?.sshTargets[0];
  return advertised ? { host: advertised.host, username: advertised.username ?? undefined } : undefined;
}

export const hasFileManager = (thread: ThreadView | undefined) => opensLocally(thread) && localOnline()
  && (platform.os === "windows" || list()?.some((editor) => editor.kind === "finder") === true);

export const canOpenEditor = (thread: ThreadView | undefined) => thread !== undefined && preferredEditorFor(thread) !== undefined
  && (opensLocally(thread) ? localOnline() : sshHost(thread.envId) !== undefined);

function remoteUrl(scheme: RemoteScheme, ssh: SshHost, path: string, isFile: boolean): string {
  const rooted = path.startsWith("/") ? path : `/${path}`;
  const encodedPath = rooted.split("/").map(encodeURIComponent).join("/");
  if (scheme.kind === "jetbrains") {
    const params = new URLSearchParams({ h: ssh.host, launchIde: "true", ideHint: scheme.product, projectHint: path });
    if (ssh.username) params.set("u", ssh.username);
    return `jetbrains://gateway/ssh/environment?${params.toString()}`;
  }
  if (scheme.kind === "zed") {
    const destination = ssh.username ? `${encodeURIComponent(ssh.username)}@${encodeURIComponent(ssh.host)}` : encodeURIComponent(ssh.host);
    return `zed://ssh/${destination}${encodedPath}`;
  }
  const plain = ssh.username ? `${ssh.username}@${ssh.host}` : ssh.host;
  const destination = plain.includes("+")
    ? Array.from(new TextEncoder().encode(JSON.stringify({ hostName: ssh.host, user: ssh.username })), (byte) => byte.toString(16).padStart(2, "0")).join("")
    : plain;
  return `${scheme.scheme}://vscode-remote/ssh-remote+${encodeURIComponent(destination)}${encodedPath}${isFile ? ":1:1" : "?windowId=_blank"}`;
}

export function editorChoicesFor(thread: ThreadView): EditorView[] {
  return opensLocally(thread)
    ? editorChoices()
    : editorChoices().filter((editor) => remoteSchemes[editor.kind] !== null);
}

export function preferredEditorFor(thread: ThreadView): EditorView | undefined {
  if (opensLocally(thread)) return preferredEditor();
  const choices = editorChoicesFor(thread);
  return choices.find((editor) => editor.kind === preferred()) ?? choices[0];
}

function openRemote(thread: ThreadView, kind: EditorKind | undefined, path: string | undefined) {
  const ssh = sshHost(thread.envId);
  const choices = editorChoicesFor(thread);
  const chosen = choices.find((editor) => editor.kind === (kind ?? preferred())) ?? choices[0];
  const scheme = chosen ? remoteSchemes[chosen.kind] : null;
  if (!ssh || !chosen || !scheme) return;
  void openUrl(remoteUrl(scheme, ssh, path ? absolutePath(thread, path) : (rootOf(thread) ?? ""), path !== undefined));
}

export function openInEditor(thread: ThreadView, kind?: EditorKind, path?: string, remember = false) {
  void loadEditors();
  if (!opensLocally(thread)) {
    if (remember && kind) preferred.set(kind);
    openRemote(thread, kind, path);
    return;
  }
  const chosen = kind ?? preferredEditor()?.kind;
  if (!chosen || !localOnline()) return;
  if (remember) preferred.set(chosen);
  if (chosen === "finder" && platform.os === "windows" && path !== undefined) {
    reveal(absolutePath(thread, path));
    return;
  }
  void reportAsync(editorOpen(thread, chosen, path));
}
