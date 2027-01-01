import { computed, signal, untracked } from "nsh";
import { toggled } from "../../lib/collections";
import { sustained, watch } from "../../lib/reactive";
import { drawerOpen, searchOpen, settingsOpen } from "../../shared/dialogs";
import { draftOf, requestDraftFocus, setDraft } from "../../shared/drafts";
import { failureText } from "../../shared/failures";
import { projectSideOverlay, reachedAsk, summonedAsk, type Summons } from "../../shared/projectPanel";
import { currentThread } from "../../store/selection";
import { dialogShown } from "../../ui/Dialog";
import { approvalsFor, hasApproval, isOnline, threadKey } from "../../store/session";
import { plainContextText } from "../../store/threads";
import type { ActionResult, AskView, ItemLayout, ThreadRef, ThreadView } from "../../store/types";
import { answerAsk, askCard, showsAsksInChat, workstreamBook, type AskRef } from "../../store/workstreams";
import { createQuestionFlow } from "../composer/questionFlow";
import { carryIntoDraft, dropFlow, flowKey, flowOf } from "../composer/questions";
import { isLive } from "../thread/rows";
import type { ThreadScope } from "../thread/scope";

const AWAY_MS = 300;
const SUMMONS_MS = 5_000;

export const asksInChat = (thread: ThreadView | undefined): boolean => !!thread?.workstream && showsAsksInChat(thread.envId);

export const asksFrom = (project: ThreadView, chat: ThreadView): boolean =>
  asksInChat(project) && (!!chat.pendingRequest || hasApproval(chat) || project.workstream?.asking.includes(chat.threadId) === true);

export const askKey = ({ envId, threadId, itemId }: AskRef) => flowKey(envId, threadId, itemId);

export function askIn(scope: ThreadScope, itemId: string): AskRef | undefined {
  const thread = scope.selection();
  return thread ? { envId: thread.envId, threadId: thread.threadId, itemId } : undefined;
}

const kinds = ["question", "secretRequest", "ask"] as const;

export function waitingAsks(scope: ThreadScope): ItemLayout[] {
  return kinds
    .flatMap((kind) => scope.itemIdsOfKind(kind))
    .flatMap((id) => scope.layout(id) ?? [])
    .filter(isLive)
    .sort((a, b) => a.createdAt - b.createdAt);
}

export const optionRow = (label: string) => `option:${label}`;
export const WRITE_ROW = "write";
export const SUBMIT_ROW = "submit";
export const SKIP_ROW = "skip";
export const SAVE_ROW = "save";
export const DECLINE_ROW = "decline";

const refusals = signal<Readonly<Record<string, { row: string; reason: string }>>>({});
const settling = signal<ReadonlySet<string>>(new Set());

const setRefusal = (key: string, refusal?: { row: string; reason: string }) =>
  refusals.update(({ [key]: _, ...rest }) => (refusal ? { ...rest, [key]: refusal } : rest));

export function refusedAsk(key: string | undefined, row: string): string | undefined {
  const refusal = key === undefined ? undefined : refusals()[key];
  return refusal?.row === row ? refusal.reason : undefined;
}

export const askShape = (ask: AskRef) => [flowOf(askKey(ask)).index, isOnline(ask.envId), refusals()[askKey(ask)]?.row].join("/");

export async function settleAsk(ask: AskRef, row: string, run: () => Promise<ActionResult>): Promise<boolean> {
  const key = askKey(ask);
  if (untracked(settling).has(key)) return false;
  setRefusal(key);
  settling.update((all) => toggled(all, key, true));
  const result = await run().catch((): ActionResult => ({ ok: false }));
  settling.update((all) => toggled(all, key, false));
  if (!result.ok && result.code !== "alreadyResolved") setRefusal(key, { row, reason: failureText(result.code, result.detail) });
  return result.ok;
}

export function createAskAnswers(ask: () => AskRef | undefined, view: () => AskView | undefined, onRefused?: (ask: AskRef, words: string) => void) {
  let pressed = SUBMIT_ROW;
  const locked = () => {
    const target = ask();
    return !target || !isOnline(target.envId) || view()?.outcome !== "waiting";
  };
  const flow = createQuestionFlow({
    item: view,
    key: () => {
      const target = ask();
      return target && askKey(target);
    },
    locked,
    onSubmit: (key, answers) => {
      const target = untracked(ask);
      if (!target) return;
      const alone = flow.questions().length === 1;
      const words = alone ? flow.draft().custom : "";
      void settleAsk(target, pressed, () => answerAsk(target, answers)).then((ok) => {
        if (ok || alone) dropFlow(key);
        if (!ok && words) onRefused?.(target, words);
      });
    },
    onDisplace: () => {},
  });
  const choose = (label: string) => {
    pressed = optionRow(label);
    flow.choose(label);
    if (flow.questions().length === 1 && !flow.active()?.multiSelect) flow.advance();
  };
  const submit = () => {
    pressed = SUBMIT_ROW;
    flow.advance();
  };
  const write = (words: string) => {
    pressed = WRITE_ROW;
    flow.type(words);
    flow.advance();
  };
  return { flow, locked, choose, submit, write };
}

export type AskAnswers = ReturnType<typeof createAskAnswers>;

const replies = signal<Readonly<Record<string, string>>>({});
const turnedDown = signal<ReadonlySet<string>>(new Set());

const setReply = (thread: ThreadRef, itemId?: string) =>
  replies.update(({ [threadKey(thread)]: _, ...rest }) => (itemId ? { ...rest, [threadKey(thread)]: itemId } : rest));

export function replyToAsk(ask: AskRef, focus = true) {
  turnedDown.update((all) => toggled(all, askKey(ask), false));
  setReply(ask, ask.itemId);
  if (focus) requestDraftFocus(ask);
}

export const replyingTo = (ask: AskRef) => replies()[threadKey(ask)] === ask.itemId;

export function createAskReply(scope: ThreadScope, empty: () => boolean) {
  const waiting = computed(() => (asksInChat(scope.thread()) ? waitingAsks(scope) : []));
  const chosen = () => {
    const thread = scope.selection();
    return thread ? replies()[threadKey(thread)] : undefined;
  };
  const itemId = computed(() => {
    const id = chosen();
    return waiting().some((item) => item.itemId === id) ? id : undefined;
  });
  const ask = () => {
    const id = itemId();
    return id === undefined ? undefined : askIn(scope, id);
  };
  const view = () => {
    const id = itemId();
    return id === undefined ? undefined : scope.item(id)?.ask ?? undefined;
  };
  const answers = createAskAnswers(ask, view, (target, words) => {
    const typed = draftOf(target);
    if (typed.trim()) setReply(target);
    setDraft(target, carryIntoDraft(typed, words));
  });
  const blocking = computed(() => waiting().findLast((item) => item.blocks && item.kind === "question")?.itemId);
  const wanted = computed(() => {
    const id = blocking();
    if (id === undefined || itemId() !== undefined || !empty()) return undefined;
    const target = askIn(scope, id);
    return target && !turnedDown().has(askKey(target)) ? id : undefined;
  });
  watch(wanted, (id) => {
    const target = id === undefined ? undefined : askIn(scope, id);
    if (target) replyToAsk(target, false);
  });
  const settled = computed(() => {
    const id = chosen();
    const item = id === undefined ? undefined : scope.layout(id);
    const target = item && !isLive(item) ? askIn(scope, item.itemId) : undefined;
    return target !== undefined && !settling().has(askKey(target));
  });
  watch(settled, (gone) => {
    const thread = scope.selection();
    if (gone && thread) setReply(thread);
  });
  const remove = () => {
    const target = ask();
    if (!target) return;
    turnedDown.update((all) => toggled(all, askKey(target), true));
    setReply(target);
  };
  const send = (text: string) => {
    const target = ask();
    const words = plainContextText(text).trim();
    if (!target || !words || answers.locked()) return;
    setDraft(target, "");
    const before = answers.flow.active()?.id;
    answers.write(words);
    const next = answers.flow.active();
    if (next && next.id !== before && next.options.length > 0 && target.itemId !== blocking()) setReply(target);
  };
  return { ask, question: () => answers.flow.active()?.question ?? "", locked: answers.locked, remove, send };
}

export type AskReply = ReturnType<typeof createAskReply>;

const onScreen = signal<ReadonlySet<string>>(new Set());
const whole = new Set<string>();
const placeOf = (scope: ThreadScope, itemId: string) => `${scope.role}/${itemId}`;

export const askOnScreen = (scope: ThreadScope, itemId: string) => onScreen().has(placeOf(scope, itemId));

export function markAskOnScreen(scope: ThreadScope, itemId: string, part: number) {
  const place = placeOf(scope, itemId);
  const shown = part >= 0.5;
  if (shown) seen.add(place);
  if (part > 0.99) whole.add(place);
  else whole.delete(place);
  if (untracked(onScreen).has(place) !== shown) onScreen.update((all) => toggled(all, place, shown));
}

export function numberedAsk(scope: ThreadScope): string | undefined {
  return waitingAsks(scope).findLast(({ itemId }) => {
    const target = askIn(scope, itemId);
    const questions = scope.item(itemId)?.ask?.questions ?? [];
    if (!target || !askOnScreen(scope, itemId)) return false;
    return (questions[Math.min(flowOf(askKey(target)).index, questions.length - 1)]?.options.length ?? 0) > 0;
  })?.itemId;
}

const seen = new Set<string>();

export function cardAfter(last: string | undefined, order: readonly string[], shown: (id: string) => boolean): string | undefined {
  const from = last === undefined ? -1 : order.indexOf(last);
  return order.find((id, index) => index > from && !shown(id)) ?? order.find((id) => !shown(id));
}

export function createAskTrail(scope: ThreadScope) {
  const inChat = () => asksInChat(scope.thread());
  const book = workstreamBook(() => (inChat() ? scope.selection() ?? undefined : undefined));
  const earlier = computed(() => {
    const thread = scope.selection();
    const oldest = scope.layout(scope.itemIds()[0] ?? "")?.createdAt;
    if (!thread || oldest === undefined || !inChat() || !scope.history()?.available()) return [];
    const asked = [
      ...book().asks.map(({ postId, at }) => ({ id: askCard(postId), at })),
      ...book().questions.map(({ threadId, item, at }) => ({ id: threadId === thread.threadId ? item.itemId : askCard(item.itemId), at })),
      ...approvalsFor(thread.threadId, thread.envId).map(({ requestId, createdAt }) => ({ id: askCard(requestId), at: createdAt })),
    ];
    return asked.filter(({ id, at }) => at < oldest && !scope.layout(id)).sort((a, b) => a.at - b.at).map(({ id }) => id);
  });
  const waiting = computed(() => (inChat() ? waitingAsks(scope) : []));
  const all = () => [...earlier(), ...waiting().map(({ itemId }) => itemId)];
  const hidden = () => all().filter((id) => !askOnScreen(scope, id));
  const away = sustained(() => hidden().length > 0, AWAY_MS);
  let last: string | undefined;
  const next = () => {
    last = cardAfter(last, all(), (id) => whole.has(placeOf(scope, id)));
    scope.seek.set(last);
  };
  const answers = ({ from, itemId }: Summons) => waiting().find((item) => {
    if (itemId) return item.itemId === itemId;
    return from ? item.childThreadId === from : !seen.has(placeOf(scope, item.itemId));
  });
  watch(() => {
    const thread = scope.selection();
    const asked = thread && scope.role === "main" && scope.itemIds().length > 0 ? summonedAsk(thread) : null;
    if (!asked) return undefined;
    const late = Date.now() - asked.at > SUMMONS_MS;
    const target = late ? undefined : answers(asked);
    return target || late || !(asked.from ?? asked.itemId) ? { itemId: target?.itemId } : undefined;
  }, (found) => {
    if (!found) return;
    reachedAsk();
    if (found.itemId) scope.seek.set(found.itemId);
  });
  return { count: () => (away() ? all().length : 0), next };
}

export const composerRests = signal(false);

function sideCovers() {
  const thread = currentThread();
  return thread !== undefined && projectSideOverlay(thread) !== undefined;
}

export const chatCovered = () => settingsOpen() || searchOpen() || drawerOpen() || dialogShown() || sideCovers();

type Typed = { ask: AskRef; values: Readonly<Record<string, string>> };
const secrets = signal<readonly Typed[]>([]);
const noValues: Readonly<Record<string, string>> = {};

export const typedSecrets = (ask: AskRef) => secrets().find((typed) => askKey(typed.ask) === askKey(ask))?.values ?? noValues;

export const typeSecret = (ask: AskRef, input: string, value: string) =>
  secrets.update((all) => [...all.filter((typed) => askKey(typed.ask) !== askKey(ask)), { ask, values: { ...typedSecrets(ask), [input]: value } }]);

export const forgetSecrets = (gone: (ask: AskRef) => boolean) => secrets.update((all) => all.filter(({ ask }) => !gone(ask)));

export function dropSettledSecrets(scope: ThreadScope) {
  const over = (ask: AskRef) => {
    const item = scope.selection()?.threadId === ask.threadId ? scope.layout(ask.itemId) : undefined;
    return !!item && !isLive(item) && !settling().has(askKey(ask));
  };
  watch(computed(() => secrets().some(({ ask }) => over(ask))), (some) => { if (some) forgetSecrets(over); });
  watch(scope.selection, (thread) => () => forgetSecrets((ask) => ask.threadId === thread?.threadId));
}
