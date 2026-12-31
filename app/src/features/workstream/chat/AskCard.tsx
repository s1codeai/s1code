import { computed, Scroll, signal, untracked, View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { sustained, watch } from "../../../lib/reactive";
import { pending } from "../../../lib/timers";
import { isOnline } from "../../../store/session";
import { secretReady } from "../../../store/threads";
import type { ApprovalView, AskView, Decision, ItemView, QuestionOptionView, SecretRequestView } from "../../../store/types";
import { decideAsk, saveAskSecret, skipAsk, type AskRef } from "../../../store/workstreams";
import { ControlRow } from "../../../ui/ControlRow";
import { Icon } from "../../../ui/Icon";
import { IconButton } from "../../../ui/IconButton";
import { KeyCap } from "../../../ui/Kbd";
import { FoldInto, foldMs } from "../../../ui/motion";
import { Pressable } from "../../../ui/Pressable";
import { scrollbarTheme } from "../../../ui/scrollbar";
import { errorStatus, StatusLine } from "../../../ui/Status";
import { askFrame, askInset, askRoom } from "../../../ui/styles";
import { Txt } from "../../../ui/Txt";
import { ApprovalActions, ApprovalDetails, approvalTitle } from "../../composer/ApprovalDock";
import { bindOptionKeys, NUMBERED } from "../../composer/optionKeys";
import { OptionMark, QuestionActions } from "../../composer/QuestionDock";
import { isSelected } from "../../composer/questions";
import { SecretActions, secretEntries, SecretFields, secretNote, secretPrivacy } from "../../composer/SecretDock";
import { ItemStep } from "../../thread/Steps";
import { scopedTestId, ThreadScopeContext, type ThreadScope } from "../../thread/scope";
import {
  askIn, askKey, asksInChat, askShape, chatCovered, composerRests, createAskAnswers, DECLINE_ROW, markAskOnScreen, numberedAsk,
  optionRow, refusedAsk, replyingTo, replyToAsk, SAVE_ROW, settleAsk, SKIP_ROW, SUBMIT_ROW, typedSecrets, typeSecret, WRITE_ROW, type AskAnswers,
} from "../asks";
import { Asker } from "./Asker";
import { AskLine } from "./AskLine";

const HOLD_MS = 500;
const SETTLE_MS = foldMs + 100;
const STATUS_ROOM = 20;

function createPlace(scope: ThreadScope, itemId: () => string, arrived: boolean) {
  let card: ViewRef | undefined;
  let last: number | undefined;
  let restless = 0;
  const calm = signal(!arrived);
  const release = pending();
  const frame = pending();
  const hold = () => {
    calm.set(false);
    release.after(HOLD_MS, () => calm.set(true));
  };
  const look = () => frame.frame(() => {
    const id = untracked(itemId);
    void Promise.all([untracked(scope.viewport)?.measure(), card?.measure()]).then(([pane, box]) => {
      if (!pane || !box || !card) return;
      const top = box.pagePosition.y - pane.pagePosition.y;
      const shown = Math.min(top + box.bounds.size.height, pane.bounds.size.height) - Math.max(top, 0);
      const most = Math.min(box.bounds.size.height, pane.bounds.size.height);
      markAskOnScreen(scope, id, most > 0 ? shown / most : Number(shown >= 0));
      const shifting = Date.now() < restless;
      if (shifting && last !== undefined && Math.abs(top - last) > 1) hold();
      last = top;
      if (shifting) look();
    });
  });
  if (arrived) hold();
  watch(() => [scope.moves(), scope.viewport()] as const, look);
  watch(() => scope.shifts(), () => {
    restless = Date.now() + SETTLE_MS;
    look();
  });
  watch(itemId, (id) => () => markAskOnScreen(scope, id, 0));
  return { calm: () => calm(), look, ref: (view: ViewRef) => { card = view; } };
}

function Head(props: { title: string; asker?: string; note?: string; hint?: string; skip?: { failed?: string; disabled: boolean; onPress: () => void } }) {
  const scope = ThreadScopeContext();
  return (
    <View class={`w-full flex-row items-start gap-2 ${askInset.head}`}>
      <View class="min-w-0 flex-1 gap-0.5">
        <If when={props.asker}>{(threadId) => <Asker threadId={threadId()} />}</If>
        <Txt size="step" weight="semibold" testID={scopedTestId(scope, "ask-title")}>{props.title}</Txt>
        <If when={props.note}>{(note) => <Txt size="ui" tone="2">{note()}</Txt>}</If>
        <If when={props.hint}>{(hint) => <Txt size="small" tone="4" testID={scopedTestId(scope, "ask-hint")}>{hint()}</Txt>}</If>
        <If when={errorStatus(props.skip?.failed)}>{(failed) => <StatusLine status={failed()} multiline />}</If>
      </View>
      <If when={props.skip}>
        {(skip) => (
          <ControlRow height={24} place="end">
            <IconButton icon="close" label={t("question.dismiss")} tip={{ placement: "top" }} disabled={skip().disabled} onPress={skip().onPress} testID={scopedTestId(scope, "ask-skip")} />
          </ControlRow>
        )}
      </If>
    </View>
  );
}

function Row(props: { mark: JSX.Element; label: string; detail?: string; refused?: string; tone: "1" | "3"; selected?: boolean; disabled: boolean; dim: boolean; testID: string; after?: JSX.Element; onPress: () => void }) {
  const scope = ThreadScopeContext();
  const detail = () => props.refused ?? props.detail;
  return (
    <Pressable shape="choice" label={props.label} description={detail()} selected={props.selected} highlightSelected={false} disabled={props.disabled}
      keepDisabledOpacity={!props.dim} onPress={props.onPress} testID={scopedTestId(scope, props.testID)}>
      <View class="w-full flex-row items-start gap-3 px-2 py-1.5">
        {props.mark}
        <View class="min-w-0 flex-1 pt-0.5">
          <Txt size="title" tone={props.tone} hoverTone="1">{props.label}</Txt>
          <If when={detail()}>{(text) => <Txt size="small" tone={props.refused ? "destructive" : "3"}>{text()}</Txt>}</If>
        </View>
        {props.after}
      </View>
    </Pressable>
  );
}

type CardProps = { itemId: string; item: ItemView; ask: AskView; target: AskRef; asker?: string; calm: () => boolean };

function QuestionCard(props: CardProps) {
  const scope = ThreadScopeContext();
  const answers: AskAnswers = createAskAnswers(() => props.target, () => props.ask);
  const { flow } = answers;
  const key = () => askKey(props.target);
  const refused = (row: string) => refusedAsk(key(), row);
  const question = () => flow.active();
  const options = (): QuestionOptionView[] => question()?.options ?? [];
  const several = () => flow.questions().length > 1;
  const multi = () => question()?.multiSelect === true;
  const locked = () => answers.locked();
  const held = () => locked() || !props.calm();
  const numbered = computed(() => scope.role === "main" && !chatCovered() && numberedAsk(scope) === props.itemId);
  const steady = sustained(numbered, HOLD_MS);
  const own = () => flow.draft().custom.trim();
  const write = () => { if (!held()) replyToAsk(props.target); };
  const skip = () => { if (!held()) void settleAsk(props.target, SKIP_ROW, () => skipAsk(props.target)); };
  bindOptionKeys({
    count: () => (steady() && !locked() ? options().length : 0),
    pick: (index) => {
      const option = options()[index];
      if (option) answers.choose(option.label);
    },
    chords: () => composerRests(),
  });
  return (
    <>
      <Head title={question()?.question ?? ""} asker={props.asker} note={props.ask.note ?? undefined} hint={multi() ? t("question.pickMany") : undefined}
        skip={props.ask.skippable ? { failed: refused(SKIP_ROW), disabled: locked(), onPress: skip } : undefined} />
      <View class={askInset.list}>
        <Each of={options()} key={(option) => option.label}>
          {(option, index) => (
            <Row testID="ask-option" label={option().label} tone="1" selected={isSelected(flow.draft(), option().label)}
              detail={option().description && option().description !== option().label ? option().description : undefined}
              refused={refused(optionRow(option().label))} disabled={held()} dim={locked()} onPress={() => answers.choose(option().label)}
              mark={<KeyCap lit={numbered()}><If when={index() < NUMBERED}><Txt size="small" tone={numbered() ? "2" : "4"} tabular>{String(index() + 1)}</Txt></If></KeyCap>}
              after={<If when={multi() || several()}><View class="pt-0.5"><OptionMark multi={multi()} selected={isSelected(flow.draft(), option().label)} /></View></If>} />
          )}
        </Each>
        <Row testID="ask-write" label={own() || t("workstream.ask.write")} tone={own() ? "1" : "3"} selected={replyingTo(props.target)} refused={refused(WRITE_ROW)}
          disabled={held()} dim={locked()} onPress={write} mark={<KeyCap lit={numbered() || options().length === 0}><Icon name="rename" size={14} tone="3" /></KeyCap>} />
      </View>
      <If when={several() || multi()}>
        <View class={askInset.foot}>
          <View class="min-w-0 flex-1 pl-1.5"><If when={several()}><Txt size="small" tone="4" tabular testID={scopedTestId(scope, "ask-progress")}>
            {t("question.progress", { current: flow.index() + 1, total: flow.questions().length })}
          </Txt></If></View>
          <QuestionActions square flow={{ ...flow, advance: answers.submit }} disabled={held()} steady={!locked()} busy={false} failed={refused(SUBMIT_ROW)} />
        </View>
      </If>
    </>
  );
}

function ApprovalCard(props: CardProps & { approval: ApprovalView }) {
  const refused = (decision: Decision) => refusedAsk(askKey(props.target), decision);
  return (
    <>
      <Head title={approvalTitle(props.approval)} asker={props.asker} />
      <Scroll scrollbar={scrollbarTheme} smoothWheel testID="approval-details" class="mt-1 max-h-60" contentClass={askInset.body}>
        <ApprovalDetails approval={props.approval} />
      </Scroll>
      <View class={askInset.foot}>
        <ApprovalActions approval={props.approval} disabled={!props.calm()} steady deciding={() => false} refused={refused}
          onDecide={(decision) => void settleAsk(props.target, decision, () => decideAsk(props.target, decision))} />
      </View>
    </>
  );
}

function SecretCard(props: CardProps & { secret: SecretRequestView }) {
  const key = () => askKey(props.target);
  const entries = () => secretEntries(props.secret, typedSecrets(props.target));
  const ready = computed(() => secretReady(props.target.envId, props.target.threadId, props.itemId, entries()));
  const locked = () => !isOnline(props.target.envId) || !props.calm();
  const save = () => {
    const values = entries();
    if (!locked() && ready()) void settleAsk(props.target, SAVE_ROW, () => saveAskSecret(props.target, values));
  };
  const decline = () => {
    if (!locked()) void settleAsk(props.target, DECLINE_ROW, () => skipAsk(props.target));
  };
  return (
    <>
      <Head title={props.secret.label} asker={props.asker} />
      <View class={`min-w-0 gap-2 ${askInset.body}`}>
        <View accessibilityLabel={secretNote(props.secret)}><Txt testID="secret-privacy" size="small" tone="3">{secretPrivacy(props.secret)}</Txt></View>
        <SecretFields card={props.secret} values={typedSecrets(props.target)} disabled={!isOnline(props.target.envId)}
          error={refusedAsk(key(), SAVE_ROW) ?? refusedAsk(key(), DECLINE_ROW)} onEdit={(input, value) => typeSecret(props.target, input, value)} onSubmit={save} />
      </View>
      <View class={askInset.foot}>
        <SecretActions card={props.secret} disabled={locked()} steady={isOnline(props.target.envId)} busy={false} ready={ready()} onSave={save} onDecline={decline} />
      </View>
    </>
  );
}

function AskCard(props: Omit<CardProps, "calm"> & { arrived: boolean }) {
  const scope = ThreadScopeContext();
  const { calm, look, ref } = createPlace(scope, () => props.itemId, untracked(() => props.arrived));
  return (
    <View ref={ref} onLayout={look} testID={scopedTestId(scope, "ask-card")} class="w-full">
      <If when={props.ask.approval}>{(approval) => <ApprovalCard {...props} calm={calm} approval={approval()} />}</If>
      <If when={props.ask.secret}>{(secret) => <SecretCard {...props} calm={calm} secret={secret()} />}</If>
      <If when={props.ask.questions.length > 0}><QuestionCard {...props} calm={calm} /></If>
      <If when={!isOnline(props.target.envId)}>
        <View class={askInset.note}><Txt size="small" tone="4" testID={scopedTestId(scope, "ask-offline")}>{t("approval.afterReconnect")}</Txt></View>
      </If>
    </View>
  );
}

const arrivalRoom = (item: ItemView) => (item.kind === "ask" ? 0 : STATUS_ROOM);

function Request(props: { itemId: string; arrived: boolean }) {
  const scope = ThreadScopeContext();
  const found = () => {
    const item = scope.item(props.itemId);
    const target = askIn(scope, props.itemId);
    return item?.ask && target ? { item, ask: item.ask, target } : undefined;
  };
  const asker = () => {
    const from = found()?.item.childThreadId;
    return from && from !== scope.threadId() ? from : undefined;
  };
  const waiting = () => found()?.ask.outcome === "waiting";
  const shape = () => {
    const target = found()?.target;
    return target && askShape(target);
  };
  let before = untracked(() => `${waiting()}/${shape()}`);
  watch(() => `${waiting()}/${shape()}`, (now) => {
    if (now !== before) scope.shifts.update((count) => count + 1);
    before = now;
  });
  return (
    <If when={waiting() && !asksInChat(scope.thread())} else={
      <If when={found()}>
        {(value) => (
          <FoldInto folded={!waiting()} shape={shape()} arrivesFrom={props.arrived ? arrivalRoom(value().item) : undefined} room={askRoom} frame={askFrame}
            line={<AskLine itemId={props.itemId} item={value().item} ask={value().ask} asker={asker()} />}>
            <AskCard itemId={props.itemId} item={value().item} ask={value().ask} target={value().target} asker={asker()} arrived={props.arrived} />
          </FoldInto>
        )}
      </If>
    }>
      <ItemStep itemId={props.itemId} tail={false} />
    </If>
  );
}

export function Ask(props: { itemId: string; arrived: () => boolean }) {
  return <Each of={[props.itemId]} key={(id) => id}>{(id) => <Request itemId={id()} arrived={untracked(props.arrived)} />}</Each>;
}
