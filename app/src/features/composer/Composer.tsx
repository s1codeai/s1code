import { threadModel } from "../../store/models";
import type { ActionResult, FollowUp, ModelSelectionView } from "../../store/types";
import { NoticeSlot } from "../../ui/Notice";
import type { NoticeChip } from "../../ui/NoticeChips";
import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { released, task, watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { projectFollowUp } from "../../store/settings";
import { HandoffBanner } from "../thread/Handoff";
import { agentsIn, approvalsFor, canSend, isInterrupted, isOnline, isRelayed, isScratchThread, projectOf, stopsAlone, threads, agentOf } from "../../store/session";
import { failureText } from "../../shared/failures";
import { resolveApproval, setThreadPlan } from "../../store/threads";
import { asksInChat, composerRests, createAskReply, createAskTrail, dropSettledSecrets, waitingAsks } from "../workstream/asks";
import { createTaskTalk } from "../workstream/taskTalk";
import { createProjectAsks, type Asked } from "./projectAsks";
import { carryIntoDraft, dropFlow, flowKey, flowText, pendingQuestion } from "./questions";
import { createQuestionFlow } from "./questionFlow";
import { QuestionActions, QuestionDock } from "./QuestionDock";
import { report, reportAsync } from "../../shared/feedback";
import { agentName, groupName, threadTitle } from "../../shared/names";
import { hideWorkbench } from "../../shared/panes";
import { draftAttachments, draftFocusRequested, draftOf, draftsChanged, setDraft, threadDraftKey } from "../../shared/drafts";
import { createBackgroundWork, userActionChip } from "../thread/BackgroundWork";
import { mainScope, scopedTestId, ThreadScopeContext, type ThreadScope } from "../thread/scope";
import { sideQuestion } from "./mentions";
import { askInSideChat, launcherBlocked } from "../workbench/actions";
import { ApprovalDock } from "./ApprovalDock";
import { pendingSecret, SecretDock } from "./SecretDock";
import { chooseModel, dropSettledChoice, pendingModel } from "./pickerState";
import { ComposerBar, type FollowUpAction } from "./ComposerBar";
import { armFresh, disarmFresh, freshArm, isClearCommand } from "./fresh";
import { ComposerShelf } from "./ComposerShelf";
import { branchChip, draftsChip, waitingChip, worktreeChip } from "./noticeChips";
import { placeStatus } from "./placeStatus";
import { ModelPicker, type PickerPanel } from "./ModelPicker";
import { BranchStatus } from "../workbench/BranchPicker";
import { isCompactCommand } from "../workbench/compact";
import { PlaceLabel } from "./PlaceLabel";

export { permissionHint, permissionLabel, permissionModes } from "./permission";

const REQUEST_SWAP_DELAY_MS = 500;
const TYPING_MS = 1_500;

type Scope = ReturnType<typeof ThreadScopeContext>;

function createRequests(scope: Scope, approveHere: boolean) {
  const inChat = () => asksInChat(scope.thread());
  const project = createProjectAsks(() => (scope === mainScope && scope.thread()?.workstream && !inChat() ? scope.thread() : undefined));
  const approvals = computed(() => (inChat() ? [] : approvalsFor(scope.threadId(), scope.envId()).slice(0, 1)));
  const mainApproval = () => approveHere ? approvals()[0] : undefined;
  const sideApproval = () => approveHere ? undefined : approvals()[0];
  const own = computed(() => {
    if (inChat() || approvals().length > 0) return undefined;
    const pending = pendingQuestion(scope.itemIdsOfKind("question").map(scope.layout));
    return pending && scope.item(pending.itemId);
  });
  const secret = computed(() => (!inChat() && approvals().length === 0 && !own() ? pendingSecret(scope.itemIdsOfKind("secretRequest").map(scope.item)) : undefined));
  const calm = released(() => approvals().length > 0, REQUEST_SWAP_DELAY_MS);
  const ask = computed(() => (!calm() || own() || secret() ? undefined : project.current()));
  const question = computed((): Asked | undefined => own() ?? ask()?.item);
  const heldUp = () => inChat() && waitingAsks(scope).some((item) => item.blocks);
  const freshAvailable = computed(() => scope.itemIds().length > 0 && approvals().length === 0 && own() === undefined && secret() === undefined && !heldUp());
  const currentId = computed(() => mainApproval()?.requestId ?? question()?.requestId ?? secret()?.itemId);
  const readyId = signal<string>();
  const activation = pending();
  watch(currentId, (id) => {
    if (readyId() === undefined && !activation.waiting()) {
      readyId.set(id);
      return;
    }
    readyId.set(undefined);
    activation.after(REQUEST_SWAP_DELAY_MS, () => readyId.set(id));
  });
  const choice = signal<string>();
  const refusal = signal<{ id: string; choice: string; reason: string }>();
  const decision = task(async (id: string, picked: string, run: () => Promise<ActionResult>) => {
    refusal.set(undefined);
    choice.set(picked);
    const result = await run().catch((): ActionResult => ({ ok: false }));
    if (!result.ok) refusal.set({ id, choice: picked, reason: failureText(result.code, result.detail) });
  });
  const deciding = (picked: string) => decision.busy() && choice() === picked;
  const refused = (id: string, picked: string) => {
    const value = refusal();
    return value?.id === id && value.choice === picked ? value.reason : undefined;
  };
  const locked = (id: string) => {
    const current = scope.thread();
    if (!current || current.archived || !isOnline(current.envId)) return true;
    if (own() && current.pendingRequestId !== id) return true;
    return currentId() !== id || readyId() !== id || decision.busy();
  };
  const submit = (id: string, picked: string, run: () => Promise<ActionResult>) => {
    if (!locked(id)) void decision(id, picked, run);
  };
  const questionKey = computed(() => {
    const entry = question();
    const envId = scope.envId();
    const threadId = ask()?.threadId ?? scope.threadId();
    return entry && envId && threadId ? flowKey(envId, threadId, entry.requestId) : undefined;
  });
  const questionLocked = () => {
    const entry = question();
    return !entry || locked(entry.requestId);
  };
  const target = () => {
    const envId = scope.envId();
    const threadId = scope.threadId();
    return envId && threadId ? { envId, threadId } : null;
  };
  const displace = (text: string) => {
    const place = target();
    if (place && text.trim()) setDraft(place, carryIntoDraft(draftOf(place), text));
  };
  const flow = createQuestionFlow({
    item: question,
    key: questionKey,
    locked: questionLocked,
    onSubmit: (key, answers) => {
      const entry = question();
      const asked = ask();
      if (!entry) return;
      submit(entry.requestId, "answer", async () => {
        const result = await (asked ? project.settle(asked, () => asked.answer(answers)) : scope.answerQuestion(entry.requestId, answers));
        if (result.ok) dropFlow(key);
        return result;
      });
    },
    onDisplace: (text) => displace(text),
  });
  const held = signal<string>();
  const folded = signal<string>();
  let typedAt = -Infinity;
  let last = { threadId: scope.threadId(), key: questionKey(), requestId: question()?.requestId };
  watch(() => ({ threadId: scope.threadId(), key: questionKey(), requestId: question()?.requestId }), (next) => {
    const before = last;
    last = next;
    if (next.threadId !== before.threadId || next.requestId === before.requestId) return;
    if (before.key && !next.key && !decision.busy()) {
      const unsent = flowText(before.key);
      dropFlow(before.key);
      displace(unsent);
    }
    if (next.requestId && Date.now() - typedAt < TYPING_MS && draftOf(target()).trim()) held.set(next.requestId);
  });
  watch(() => draftFocusRequested(target()) && draftOf(target()).trim() !== "" && question()?.requestId, (id) => { if (id) held.set(id); });
  watch(() => draftOf(target()).trim() === "", (empty) => { if (empty) held.set(undefined); });
  const open = () => {
    const id = question()?.requestId;
    return id !== undefined && id !== held() && id !== folded() && !isInterrupted(scope.envId() ?? "");
  };
  const fold = () => folded.set(question()?.requestId);
  const unfold = () => {
    held.set(undefined);
    folded.set(undefined);
  };
  const typed = () => { typedAt = Date.now(); };
  const dismissal = () => {
    const entry = question();
    if (!entry?.byMessage) return;
    const asked = ask();
    return { busy: deciding("dismiss"), onPress: () => submit(entry.requestId, "dismiss", () => (asked ? project.settle(asked, asked.dismiss) : scope.dismissQuestion(entry.requestId))) };
  };
  const left = () => flow.questions().length - flow.index();
  return { open, fold, unfold, typed, dismissal, left, deciding, refused, mainApproval, sideApproval, ask, question, secret, currentId, locked, submit, flow, questionLocked, freshAvailable };
}

type Requests = ReturnType<typeof createRequests>;

function Dock(props: { requests: Requests }) {
  const scope = ThreadScopeContext();
  const requests = props.requests;
  const asking = () => {
    const asked = requests.ask();
    if (asked) return asked.chat ? t("question.askingChat", { chat: asked.chat }) : t("question.deciding");
    const thread = scope.thread();
    return t("question.asking", { agent: thread ? agentName(thread.agentId, thread.envId) : "" });
  };
  return (
    <>
      <NoticeSlot when={requests.mainApproval()} identity={scope.threadId()} swap={requests.mainApproval()?.requestId}>
        {(approval) => (
          <Each of={[approval()]} key={(entry) => entry.requestId}>
            {(entry) => <ApprovalDock
              approval={entry()}
              disabled={requests.locked(entry().requestId)}
              deciding={requests.deciding}
              refused={(choice) => requests.refused(entry().requestId, choice)}
              onDecide={(choice) => requests.submit(entry().requestId, choice, () => resolveApproval(entry(), choice))}
            />}
          </Each>
        )}
      </NoticeSlot>
      <NoticeSlot when={requests.open() ? requests.question() : undefined} identity={scope.threadId()} swap={requests.question()?.requestId}>
        {(question) => (
          <Each of={[question()]} key={(entry) => entry.requestId}>
            {() => <QuestionDock flow={requests.flow} title={asking()} disabled={requests.questionLocked()} onFold={requests.fold} dismiss={requests.dismissal()} />}
          </Each>
        )}
      </NoticeSlot>
      <NoticeSlot when={requests.secret()} identity={scope.threadId()} swap={requests.secret()?.itemId}>
        {(secret) => (
          <Each of={[secret()]} key={(entry) => entry.itemId}>
            {(entry) => (
              <If when={entry().secret}>
                {(card) => (
                  <SecretDock
                    item={entry()}
                    card={card()}
                    disabled={requests.locked(entry().itemId)}
                    onSave={(values) => scope.answerSecret(entry().itemId, values)}
                    onDecline={() => scope.declineSecret(entry().itemId)}
                  />
                )}
              </If>
            )}
          </Each>
        )}
      </NoticeSlot>
    </>
  );
}

export function ThreadPicker(props: { panel: PickerPanel }) {
  const scope = ThreadScopeContext();
  const thread = scope.thread;
  const parent = () => {
    const id = thread()?.parentThreadId;
    return id ? threads().find((candidate) => candidate.threadId === id && candidate.envId === scope.envId()) : undefined;
  };
  const selection = () => {
    const current = thread();
    if (!current) return;
    return pendingModel(scope) ?? threadModel(current);
  };
  const choose = (choice: ModelSelectionView) => chooseModel(scope, choice);
  return (
    <ModelPicker
      panel={props.panel}
      owner={scope.threadId() ?? undefined}
      envId={thread()?.envId ?? ""}
      catalog={agentsIn(thread()?.envId ?? "")}
      testID={scopedTestId(scope, "agent-menu")}
      agentTestID={scopedTestId(scope, "agent")}
      selection={selection()}
      permission={thread()?.permissionMode ?? "approvalRequired"}
      permissionCeiling={parent()?.permissionMode}
      agentLockReason={thread()?.parentThreadId ? t("agent.childLocked") : undefined}
      switchingContext
      onChoose={choose}
      onPermission={(mode) => {
        if (mode !== thread()?.permissionMode) reportAsync(scope.updatePermission(mode));
      }}
    />
  );
}

export function followUpFor(scope: ThreadScope, compact: boolean): FollowUpAction | undefined {
  const thread = scope.thread();
  if (!thread?.busy) return undefined;
  const sameAgent = (pendingModel(scope)?.agentId ?? thread.agentId) === thread.agentId;
  const canSteer = !compact && sameAgent && scope.steerable() && freshArm(thread.threadId) === undefined;
  const mode: FollowUp = canSteer ? projectFollowUp(thread) : "queue";
  return { mode, canSteer };
}

export function followUpPlaceholder(action: FollowUpAction | undefined) {
  if (!action) return t("composer.followUp");
  return action.mode === "steer" ? t("composer.steer") : t("composer.queue");
}

export function Composer(props: { floating?: boolean }) {
  const scope = ThreadScopeContext();
  const requests = createRequests(scope, scope.role === "main" || props.floating === true);
  const answering = requests.open;
  const agent = () => {
    const thread = scope.thread();
    return thread && agentOf(thread.agentId, thread.envId);
  };
  const reachable = () => {
    const thread = scope.thread();
    return !thread || canSend(thread.envId);
  };
  const recovery = () => scope.thread()?.worktreeRecovery;
  const blocked = () => Boolean(scope.thread()?.handoff?.frozen || (recovery() && recovery() !== "restorable"));
  const setup = () => scope.thread()?.worktreeSetup;
  const busy = () => scope.thread()?.busy ?? false;
  const draftTarget = () => {
    const threadId = scope.threadId();
    const envId = scope.envId();
    return threadId && envId ? { envId, threadId } : null;
  };
  const talk = createTaskTalk(() => (scope === mainScope && scope.thread()?.workstream ? scope.thread() : undefined), "task-talk");
  const draft = () => draftOf(talk()?.draftKey ?? draftTarget());
  const attachments = () => {
    const thread = scope.thread();
    const next = pendingModel(scope);
    const target = thread && next ? agentOf(next.agentId, thread.envId) : agent();
    return target?.capabilities.attachments === true;
  };
  const hasImages = () => draftAttachments(threadDraftKey(draftTarget())).length > 0;
  const sendable = (text: string) => text.trim().length > 0 || hasImages();
  const reply = createAskReply(scope, () => !sendable(draft()));
  const trail = createAskTrail(scope);
  dropSettledSecrets(scope);
  const focused = signal(false);
  if (scope === mainScope) watch(() => focused() && !sendable(draft()), (rests) => composerRests.set(rests));
  const deliver = task(async (text: string, followUp?: FollowUp) => {
    const threadId = scope.threadId();
    const target = draftTarget();
    const side = scope === mainScope ? sideQuestion(text) : null;
    try {
      if (side !== null) {
        askInSideChat(side);
        return;
      }
      if (threadId && isClearCommand(text)) {
        if (requests.freshAvailable()) {
          armFresh(threadId);
          setDraft(target, "");
        }
        return;
      }
      const arm = freshArm(threadId);
      if (!target) return;
      const compact = isCompact(text);
      const selection = compact ? undefined : pendingModel(scope);
      const result = scope.stageMessage(target, text, { freshContext: !compact && arm !== undefined, followUp, selection });
      if (!result.ok) return report(result);
      draftsChanged();
      if (!compact && threadId && arm !== undefined) disarmFresh(threadId, arm);
    } catch {
      report({ ok: false });
    }
  });
  const send = (text: string, followUp?: FollowUp) => {
    if (!setup() && !blocked() && reachable() && sendable(text)) void deliver(text, followUp);
  };
  const isCompact = (text: string) => isCompactCommand(text) && !hasImages();
  watch(() => [scope.thread(), scope.queued()], () => dropSettledChoice(scope));
  const followUp = computed(() => {
    if (isClearCommand(draft()) || (scope === mainScope && sideQuestion(draft()) !== null)) return undefined;
    return followUpFor(scope, isCompact(draft()));
  });
  const relayed = () => isRelayed(scope.thread());
  const plain = () => scope === mainScope && !!scope.thread()?.workstream;
  const placeholder = () => {
    const thread = scope.thread();
    if (thread?.workstream && !busy()) return thread.hasActivity ? t("workstream.message", { name: threadTitle(thread) }) : t("workstream.firstMessage");
    return relayed() ? t("composer.queueForSubagent") : followUpPlaceholder(followUp());
  };
  const id = (name: string) => scopedTestId(scope, name);
  const identity = scope.threadId;
  const worktree = worktreeChip(scope.thread, identity, id("worktree-restore"));
  const drift = branchChip(scope.thread, identity, draft, id("branch-drift"));
  const status = placeStatus(() => scope.thread()?.envId, identity);
  const placed = () => (scope === mainScope && !plain()) || (status() !== undefined && !status()?.update);
  const docked = () => requests.mainApproval() !== undefined || requests.open() || requests.secret() !== undefined;
  const waiting = waitingChip(scope.thread, docked, () => asksInChat(scope.thread()));
  const background = scope === mainScope ? createBackgroundWork(waiting.threadId) : undefined;
  const questionChip = (): NoticeChip | undefined => {
    const base = { id: "question", testID: id("question-chip") };
    if (!requests.question() || requests.open()) return undefined;
    const chat = requests.ask()?.chat;
    return { ...base, state: "reply", label: chat ? t("waiting.answer", { title: chat }) : t("question.reply"), note: requests.left() > 1 ? String(requests.left()) : undefined, onPress: requests.unfold };
  };
  const sideApprovalChip = (): NoticeChip | undefined => requests.sideApproval()
    ? { id: "approval", state: "reply", label: t("crew.showApprovals"), testID: "side-review-in-main", onPress: hideWorkbench }
    : undefined;
  const askChip = (): NoticeChip | undefined => trail.count() > 0
    ? { id: "asks", state: "reply", label: tn("workstream.ask.waiting", trail.count()), short: String(trail.count()), testID: id("asks-chip"), onPress: trail.next }
    : undefined;
  const chips = computed((): NoticeChip[] => {
    const main = scope === mainScope;
    const asks = docked() ? [] : [askChip(), questionChip(), sideApprovalChip(), main && !requests.question() ? waiting.chip() : undefined, main ? userActionChip() : undefined];
    const place = plain() ? [] : [worktree(), docked() ? undefined : drift()];
    const online = [...asks, ...place, draftsChip(id("drafts-notice"))];
    return [plain() ? undefined : background?.chip(), ...(isInterrupted(scope.envId() ?? "") ? [] : online)].filter((chip) => chip !== undefined);
  });
  const fresh = () => !requests.currentId() && freshArm(scope.threadId()) !== undefined;
  const ways = {
    dock: { placeholder: () => requests.flow.placeholder(), disabled: requests.questionLocked, send: () => requests.flow.advance() },
    reply: { placeholder: () => t("question.answer"), disabled: () => !draft().trim() || reply.locked(), send: (text: string) => reply.send(text) },
    task: { placeholder: () => talk()?.placeholder ?? "", disabled: () => !draft().trim() || !reachable(), send: (text: string, mode?: FollowUp) => talk()?.send(text, mode, send) },
    message: { placeholder, disabled: () => !sendable(draft()) || deliver.busy() || !!setup() || blocked() || !reachable(), send },
  };
  const composing = () => {
    if (answering()) return ways.dock;
    if (talk()) return ways.task;
    return reply.ask() ? ways.reply : ways.message;
  };
  return (
    <View testID={id("composer")} class="w-full self-center">
      <HandoffBanner />
      <If when={!scope.thread()?.handoff?.frozen}>
      <ComposerShelf chips={chips()} />
      <Dock requests={requests} />
      <View class="w-full">
        <ComposerBar
          envId={scope.thread()?.envId ?? scope.envId() ?? ""}
          project={projectOf(scope.thread())}
          lead={plain() && !answering() ? scope.thread() : undefined}
          threadId={scope.threadId()}
          agentId={scope.thread()?.agentId}
          planID={id("plan-mode")}
          plan={agent()?.capabilities.plan && !scope.thread()?.parentThreadId ? {
            active: scope.thread()?.interactionMode === "plan",
            onChange: (plan) => {
              const thread = scope.thread();
              if (thread) reportAsync(setThreadPlan(thread, plan));
            },
          } : undefined}
          sideCommand={scope === mainScope && launcherBlocked("side") === null}
          delegate={scope === mainScope && !scope.thread()?.parentThreadId && !scope.thread()?.archived && !setup() && !recovery() && reachable()}
          fresh={fresh() ? {
            testID: id("fresh-session"),
            onKeep: () => {
              const threadId = scope.threadId();
              if (threadId) disarmFresh(threadId);
            },
          } : undefined}
          onClear={requests.freshAvailable() ? () => {
            const threadId = scope.threadId();
            if (threadId) armFresh(threadId);
          } : undefined}
          inputID={id("composer-input")}
          barID={id("composer-bar")}
          plusID={id("plus-menu")}
          sendID={id("send")}
          stopID={id("stop")}
          attachments={attachments() && !answering() && !talk() && !reply.ask()}
          attachKey={answering() ? null : talk()?.draftKey ?? threadDraftKey(draftTarget())}
          draftKey={answering() ? undefined : talk()?.draftKey}
          sendAction={answering() ? undefined : talk()?.action}
          reply={talk()?.reply ?? (reply.ask() ? { testID: id("reply-bar"), label: t("workstream.ask.replying", { question: reply.question() }), onRemove: reply.remove } : undefined)}
          onFocusChange={(next) => focused.set(next)}
          draft={answering() ? requests.flow.draft().custom : draft()}
          onChange={(value, edit) => {
            if (answering()) return requests.flow.type(value);
            requests.typed();
            setDraft(talk()?.draftKey ?? draftTarget(), value, edit);
          }}
          placeholder={composing().placeholder()}
          followUp={answering() || talk() || reply.ask() ? undefined : followUp()}
          showStop={busy() && stopsAlone(scope.thread()) && !sendable(draft()) && !talk()}
          disabled={composing().disabled()}
          onSend={(text, mode) => composing().send(text, mode)}
          actions={answering() ? () => (
            <QuestionActions
              flow={requests.flow}
              disabled={requests.questionLocked()}
              busy={requests.deciding("answer")}
              failed={requests.refused(requests.question()?.requestId ?? "", "answer")}
              stop={busy() ? { testID: id("stop"), onPress: () => reportAsync(scope.cancelRun()) } : undefined}
            />
          ) : undefined}
          onStop={() => reportAsync(scope.cancelRun())}
          settingsLocked={plain()}
          picker={(panel) => <If when={!plain()}><ThreadPicker panel={panel} /></If>}
          statusLeading={
            <>
              <If when={scope.thread()}>
                {(thread) => <>
                  <If when={placed()}>
                    <PlaceLabel testID={id("composer-place")} envId={thread().envId} name={groupName(projectOf(thread()))} scratch={isScratchThread(thread())}
                      status={status()} identity={identity()} />
                  </If>
                  <If when={!plain()}><BranchStatus thread={thread()} testID={id("composer-branch-picker")} slotted={placed()} /></If>
                </>}
              </If>
              {background?.details()}
            </>
          }
          controlsBelow={!plain() || status() !== undefined}
          controlsTestID={id("composer-controls")}
        />
      </View>
      </If>
    </View>
  );
}
