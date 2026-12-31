import { computed, signal } from "nsh";
import { t } from "nsh/i18n";
import { json, persisted } from "../../lib/persisted";
import { appendDraftContext, draftAttachments, draftOf, requestDraftFocus, setDraft } from "../../shared/drafts";
import { launchOf } from "../../store/launches";
import { threadModel } from "../../store/models";
import { newThreadPermission, newThreadSelection } from "../../store/selection";
import { canSend, projectOf, threadKey, threadOf, workspacesIn } from "../../store/session";
import { composerDrafts } from "../../store/threads";
import type { ForgeListKind, ForgeTargetView, ModelSelectionView, PermissionMode, ThreadRef, ThreadView } from "../../store/types";
import { startLaunch, typingElsewhere } from "../newthread/launch";
import type { SelectionRecord } from "../workbench/selection";
import type { Ask } from "./PullRequestReview";
import { sideChatBlocked } from "../workbench/actions";

const isRef = (value: unknown): value is ThreadRef => {
  const ref = value as Partial<ThreadRef> | null;
  return typeof ref?.envId === "string" && typeof ref.threadId === "string";
};

const placeholders: Record<ForgeListKind, () => string> = {
  pullRequests: () => t("pr.chatPlaceholder"), issues: () => t("issue.chatPlaceholder"),
};

const savedChats = 100;
const bindings = persisted<Record<string, ThreadRef>>("pull-request-chats", {}, json((data) => {
  if (!data || typeof data !== "object" || Array.isArray(data)) return undefined;
  return Object.fromEntries(Object.entries(data).filter((entry): entry is [string, ThreadRef] => isRef(entry[1])));
}));

type Progress = { open?: boolean; launch?: string };
const progress = signal<Record<string, Progress>>({});
const patch = (key: string, change: Progress) => progress.update((all) => ({ ...all, [key]: { ...all[key], ...change } }));

function bind(key: string, thread: ThreadRef | undefined) {
  bindings.update((saved) => {
    const kept = Object.entries(saved).filter(([id]) => id !== key);
    return Object.fromEntries([...kept, ...(thread ? [[key, thread] as const] : [])].slice(-savedChats));
  });
}

function appendDraft(key: string, text: string, selection?: SelectionRecord) {
  if (selection) appendDraftContext(key, { ...selection, version: 1, contextId: "" });
  if (!text.trim()) return;
  const current = draftOf(key);
  setDraft(key, selection ? `${current.trimEnd()} ${text.trim()}` : [current.trimEnd(), text.trim()].filter(Boolean).join("\n\n"));
}

export function useReviewChat(props: { target: ForgeTargetView; url: string; chatParent?: ThreadView }, kind: ForgeListKind = "pullRequests") {
  const key = computed(() => JSON.stringify([props.target.envId, props.chatParent?.threadId ?? props.target.projectId, props.url.toLowerCase()]));
  const state = (): Progress => progress()[key()] ?? {};
  const thread = computed(() => {
    const saved = bindings()[key()];
    const found = saved && threadOf(saved.threadId, saved.envId);
    return found && !found.archived ? found : undefined;
  });
  const launch = () => launchOf(state().launch ?? null);
  const draftKey = computed(() => composerDrafts.key(props.target.envId, `pull-request-${key()}`));
  const forks = () => props.chatParent !== undefined && !props.chatParent.archived && props.chatParent.hasActivity;
  const project = () => workspacesIn(props.target.envId).find((entry) => entry.projectId === props.target.projectId) ?? projectOf(props.chatParent);
  const selection = signal<ModelSelectionView | undefined>(undefined);
  const permission = signal<PermissionMode | undefined>(undefined);
  const parent = () => forks() ? props.chatParent : undefined;
  const chosenModel = () => {
    const from = parent();
    return selection() ?? (from ? threadModel(from) : newThreadSelection(project()?.projectId, props.target.envId));
  };
  const chosenPermission = () => permission() ?? parent()?.permissionMode ?? newThreadPermission(props.target.envId, project()?.projectId);
  const blocked = (): string | null => {
    if (thread() || launch()) return null;
    if (!canSend(props.target.envId)) return t("failure.disconnected");
    const from = parent();
    if (from) return sideChatBlocked(from);
    return project() && chosenModel() ? null : t("pr.chatUnavailable");
  };
  const compose = (text: string) => text.includes(props.url) ? text
    : [text.trimEnd(), `[#${props.target.number}](${props.url})`].filter(Boolean).join("\n\n");

  function send(text: string) {
    const id = key();
    const place = project();
    const model = chosenModel();
    if (!place || !model) return;
    const from = parent();
    const bound = (created: ThreadRef) => {
      bind(id, created);
      if (progress()[id]?.open && !typingElsewhere()) requestDraftFocus(created);
    };
    const started = startLaunch({
      target: place.name, text: compose(text), files: draftAttachments(draftKey()),
      choice: {
        envId: props.target.envId, key: draftKey(), session: null, projectId: place.projectId, agentId: model.agentId, selection: model,
        permission: chosenPermission(), plan: false, workspace: { mode: "root" },
      },
      ...(from ? { side: { parent: from, changed: selection() !== undefined, present: () => progress()[id]?.launch === started, landed: bound } } : { claimed: bound }),
    });
    if (started) patch(id, { launch: started });
  }

  const open = () => state().open === true;
  const focusComposer = () => {
    const current = thread();
    if (current) requestDraftFocus(current);
  };
  function show(ready?: (target: string) => void) {
    if (blocked()) return;
    patch(key(), { open: true });
    const current = thread();
    if (current) ready?.(composerDrafts.key(current.envId, current.threadId));
    if (current) focusComposer();
    else ready?.(launch()?.id ?? draftKey());
  }
  const hide = () => patch(key(), { open: false });
  function renew() {
    const id = key();
    bind(id, undefined);
    patch(id, { launch: undefined });
  }
  const ask: Ask = (message, selection) => show((target) => appendDraft(target, message, selection));
  return {
    key, thread, launch, open, show: () => show(), hide, ask, send, renew, blocked, draftKey, forks, project,
    placeholder: placeholders[kind], number: () => props.target.number, envId: () => props.target.envId,
    available: () => blocked() === null,
    model: chosenModel, permission: chosenPermission,
    choose: selection.set, permit: permission.set,
    identity: () => { const current = thread(); return current ? threadKey(current) : null; },
    parent: () => props.chatParent,
  };
}

export type ReviewChatState = ReturnType<typeof useReviewChat>;
