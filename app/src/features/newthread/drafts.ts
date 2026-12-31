import { batch, computed, signal } from "nsh";
import { t } from "nsh/i18n";
import { offerUndo } from "../../shared/notices";
import { draftAttachments, draftOf, draftsChanged } from "../../shared/drafts";
import type { LaunchChoice } from "../../store/launches";
import { newDrafts, saveNewDrafts, type NewDraft } from "../../store/newDrafts";
import { composedKey, draftSession, startNewThread, type ProjectTarget } from "../../store/selection";
import { composerDrafts, titleFrom } from "../../store/threads";
import { restoreChoices } from "./choices";

const firstVisit = signal<string | null>(null);
let discards = 0;

const hasContent = (key: string) => draftOf(key).trim().length > 0 || draftAttachments(key).length > 0;
const written = computed(() => newDrafts().filter(({ choice }) => hasContent(choice.key)).map(({ choice }) => choice.key).join("\n"));
const beingStarted = computed(() => firstVisit() !== null && firstVisit() === composedKey() ? firstVisit() : null);

export const listedDrafts = computed(() => {
  const keys = written().split("\n");
  return newDrafts().filter(({ choice: { key } }) => keys.includes(key) && key !== beingStarted());
});

export const selectedDraft = () => listedDrafts().find(({ choice }) => choice.key === composedKey());

export const draftTitle = ({ choice: { key, envId } }: NewDraft) =>
  titleFrom(draftOf(key), envId) || (draftAttachments(key)[0]?.name ?? t("nav.newChat"));

function put(draft: NewDraft) {
  const { key } = draft.choice;
  const others = newDrafts().filter(({ choice }) => choice.key !== key && hasContent(choice.key));
  saveNewDrafts([...others, draft].sort((a, b) => b.startedAt - a.startedAt));
}

export function keepDraft(choice: LaunchChoice) {
  if (!hasContent(choice.key)) return;
  const known = newDrafts().find((draft) => draft.choice.key === choice.key);
  if (known && JSON.stringify(known.choice) === JSON.stringify(choice)) return;
  batch(() => {
    if (!known) firstVisit.set(choice.key);
    put({ choice, startedAt: known?.startedAt ?? Date.now() });
  });
}

export function openDraft({ choice }: NewDraft) {
  batch(() => {
    firstVisit.set(null);
    startNewThread(undefined, { session: choice.session });
    restoreChoices(choice);
  });
}

export function resumeNewChat(target: ProjectTarget) {
  batch(() => {
    firstVisit.set(null);
    startNewThread(target, { session: draftSession() });
  });
}

export function returnToNewChat(session: string | null) {
  const draft = newDrafts().find(({ choice }) => choice.session === session && hasContent(choice.key));
  if (draft) openDraft(draft);
  else startNewThread(undefined, { session });
}

export function discardDraft(draft: NewDraft) {
  const { key, envId } = draft.choice;
  const id = composerDrafts.key(envId, `discarded-${++discards}`);
  const title = draftTitle(draft);
  const open = composedKey() === key;
  batch(() => {
    composerDrafts.setAside(key, id);
    if (open) startNewThread();
    draftsChanged();
  });
  const landed = open ? composedKey() : null;
  offerUndo({
    key: "draft",
    icon: "trash",
    text: (count) => count > 1 ? t("notice.draft.many", { count }) : t("notice.draft.one", { title }),
    undo: () => batch(() => {
      if (!composerDrafts.returnLaunch(id)) composerDrafts.rejoinLaunch(id);
      draftsChanged();
      put(draft);
      if (landed !== null && landed === composedKey() && (landed === key || !hasContent(landed))) openDraft(draft);
    }),
    gone: () => {
      composerDrafts.finishLaunch(id);
      draftsChanged();
    },
  });
}
