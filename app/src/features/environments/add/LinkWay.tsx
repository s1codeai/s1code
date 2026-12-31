import { cleanup, resource, signal, untracked, View } from "nsh";
import { t } from "nsh/i18n";
import { formatWholeSeconds } from "../../../i18n/format";
import { latest, task, watch } from "../../../lib/reactive";
import { CopyButton } from "../../../shared/CopyButton";
import { failureText } from "../../../shared/failures";
import { cancelPairing, confirmPairing, hostAccess, previewPairing } from "../../../store/environments";
import { environmentOf, LOCAL, localOnline } from "../../../store/session";
import type { ActionResult, ComputerAccess, FailureCode, PairingPreview } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { Checkbox } from "../../../ui/Checkbox";
import { DialogField } from "../../../ui/Dialog";
import { Glyph } from "../../../ui/Glyph";
import { Icon } from "../../../ui/Icon";
import { errorStatus, StatusLine } from "../../../ui/Status";
import { callout, valueFrame } from "../../../ui/styles";
import { TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { refreshAccess } from "../accessRevision";
import { includesPairingCode, ownDeviceName, worksOnlyThere } from "../actions";
import { localEnvironmentAvailable } from "../LocalEnvironment";
import { linkClock } from "../PairingInvite";
import {
  canOpenTailnet, computerAnswer, computerLink, computerLinkError, computerLinkShown, issueComputerLink, unreachableHere,
} from "./computerLink";
import { formHeight, type WayContext, type WayView } from "./way";

type Found = PairingPreview & { attemptId: string };

const unanswered = new Set<FailureCode | null | undefined>(["remoteEndpointUnavailable", "remoteRefused", "remoteTimeout", "remoteDns"]);

function returnProblem(result: ActionResult): string {
  const interrupted = result.code === "disconnected" || result.code === "permissionExpired" || result.code === "pairingExpired";
  return interrupted ? t("add.link.returnInterrupted") : t("add.link.returnBlocked");
}

function MakeLink(props: { ready: WayContext["ready"] }) {
  computerLinkShown.set(true);
  cleanup(() => computerLinkShown.set(false));
  const now = linkClock(() => computerLink()?.expiresAt ?? 0);
  const left = () => (computerLink()?.expiresAt ?? 0) - now();
  const expired = () => computerAnswer()?.code === "permissionExpired" || (!!computerLink() && left() <= 0);
  const endpoint = () => expired() ? undefined : computerLink()?.endpoints[0];
  const earlier = untracked(computerAnswer);
  watch(computerAnswer, (answer) => {
    if (answer !== earlier && answer?.ok && answer.id) props.ready({ envId: answer.id });
  });
  if (!untracked(endpoint)) void issueComputerLink();
  const outcome = () => {
    const answer = computerAnswer();
    if (computerLinkError()) return computerLinkError();
    if (expired()) return t("sharing.expired");
    if (!answer || answer.ok) return undefined;
    return answer.code === "alreadyExists" ? t("machines.returnKnown") : t("machines.returnFailed");
  };
  return (
    <View class="gap-3 pt-1" testID="add-machine-invite">
      <If when={endpoint()} else={
        <If when={unreachableHere()} else={
          <If when={issueComputerLink.busy()}>
            <View class="h-7 flex-row items-center gap-2"><Glyph kind="spin" /><Txt tone="3">{t("machines.preparing")}</Txt></View>
          </If>
        }>
          <Txt tone="2" testID="add-machine-unreachable">{canOpenTailnet() ? t("machines.tailnetHint") : t("machines.needAddress")}</Txt>
        </If>
      }>
        {(address) => (
          <>
            <Txt tone="2">{t("add.link.openThere")}</Txt>
            <View class={valueFrame}>
              <View class="min-w-0 flex-1"><Txt size="code" tone="2" lines={1}>{address().origin}</Txt></View>
              <CopyButton variant="solid" label={t("sharing.copyLink")} text={() => address().link} testID="add-machine-invite-copy" />
            </View>
            <Txt size="small" tone="3">{t("add.link.trust")}</Txt>
            <View class="h-5 flex-row items-center gap-2">
              <Glyph kind="spin" />
              <Txt size="small" tone="3" tabular>{t("add.link.waiting", { duration: formatWholeSeconds(Math.max(1000, left())) })}</Txt>
            </View>
          </>
        )}
      </If>
      <If when={computerAnswer()?.ok && !computerAnswer()?.id}><Txt tone="2">{t("machines.otherOnly")}</Txt></If>
      <StatusLine status={errorStatus(outcome(), { testID: "add-machine-error" })} multiline />
    </View>
  );
}

export function linkWay(context: WayContext, start: { address?: string; incoming?: Promise<PairingPreview>; alone: boolean }): WayView {
  const given = start.address ?? "";
  const address = signal(given);
  const code = signal("");
  const problem = signal<string | null>(null);
  const found = signal<Found | null>(null);
  const checking = signal(false);
  const making = signal(false);
  const both = signal(true);
  const attempt = latest();
  const needsCode = () => address().trim() !== "" && !includesPairingCode(address());
  const complete = () => address().trim() !== "" && (!needsCode() || code().trim() !== "");
  const canHost = () => found()?.computer === true && localEnvironmentAvailable() && localOnline() && !context.expected();
  const local = resource(() => canHost() && found()?.attemptId, () => hostAccess(LOCAL));
  const returning = (): ComputerAccess => {
    const plan = local();
    if (!canHost() || !plan || plan.error) return "oneWay";
    if (plan.computerOrigin) return "both";
    return plan.tailnetAccess != null ? "enableTailnet" : "oneWay";
  };
  const name = () => found()?.label ?? t("env.remote");
  const silence = () => !start.alone && worksOnlyThere(address()) ? t("add.link.onlyThere") : t("add.link.unreachable");
  const drop = () => {
    attempt();
    checking.set(false);
    const held = untracked(found);
    if (held) cancelPairing(held.attemptId);
    found.set(null);
    problem.set(null);
  };
  cleanup(drop);
  const connect = task(async () => {
    const held = found();
    if (!held) return;
    const live = attempt();
    problem.set(null);
    const access = both() ? returning() : "oneWay";
    const result = await confirmPairing(held.attemptId, ownDeviceName(), access).catch(() => null);
    if (held.computer) refreshAccess();
    if (!live()) return;
    if (!result?.id) {
      if (result?.code === "pairingExpired") found.set(null);
      problem.set(failureText(result?.code));
      return;
    }
    context.ready({ envId: result.id, name: held.label, note: result.ok || access === "oneWay" ? undefined : returnProblem(result) });
  });
  const read = async (request: Promise<PairingPreview>, review: boolean) => {
    const live = attempt();
    problem.set(null);
    checking.set(true);
    const next = await request.catch(() => null);
    if (!live()) {
      if (next?.attemptId) cancelPairing(next.attemptId);
      return;
    }
    checking.set(false);
    if (!next?.attemptId) return problem.set(unanswered.has(next?.code) ? silence() : failureText(next?.code));
    found.set({ ...next, attemptId: next.attemptId });
    if (!review && !next.computer) void connect();
  };
  if (start.incoming) void read(start.incoming, true);
  const submit = () => {
    if (making()) return;
    if (found()) return void connect();
    if (!checking() && complete()) void read(previewPairing(address(), needsCode() ? code() : undefined, context.expected()), false);
  };
  const paste = () => (
    <View class="gap-2" testID="add-machine-link-form">
      <DialogField label={t("add.way.link")} hint={t("add.link.hint")}>
        <TextField testID="add-machine-link" label={t("add.way.link")} placeholder={t("add.link.placeholder")} value={address()} width="full"
          masked={includesPairingCode(address())} autoFocus submitOnly onCommit={submit}
          onEdit={(value) => { if (address().trim() !== value.trim()) code.set(""); address.set(value); problem.set(null); }} />
      </DialogField>
      <If when={needsCode()}>
        <DialogField label={t("remote.pair.code")}>
          <TextField testID="add-machine-code" label={t("remote.pair.code")} placeholder={t("remote.pair.codePlaceholder")} value={code()} width="full" mono
            submitOnly onCommit={submit} onEdit={(value) => { code.set(value); problem.set(null); }} />
        </DialogField>
      </If>
      <If when={localEnvironmentAvailable() && !context.expected() && !needsCode()}>
        <DialogField label={t("add.link.none")}>
          <Button variant="outline" label={t("add.link.make")} disabled={!localOnline()} onPress={() => { problem.set(null); making.set(true); }} testID="add-machine-make-link" />
        </DialogField>
      </If>
      <If when={problem()}>
        {(text) => <DialogField label=""><StatusLine status={errorStatus(text(), { testID: "add-machine-error" })} multiline /></DialogField>}
      </If>
    </View>
  );
  const review = (held: Found) => (
    <View class="gap-3 pt-1" testID="add-machine-review">
      <View class={`flex-row items-center gap-2 ${callout}`}>
        <Icon name="cloud" size={16} tone="3" />
        <View class="min-w-0 flex-1">
          <Txt weight="medium" lines={1}>{held.label ?? held.origin ?? ""}</Txt>
          <If when={held.origin}>{(origin) => <Txt size="code" tone="3" lines={1}>{origin()}</Txt>}</If>
        </View>
      </View>
      <If when={held.computer && localEnvironmentAvailable()} else={<Txt size="small" tone="3">{environmentOf(held.envId ?? "") ? t("add.link.known") : t("add.link.review")}</Txt>}>
        <Checkbox testID="add-machine-both" checked={both() && returning() !== "oneWay"} label={t("add.link.both", { name: name() })}
          disabled={connect.busy() || local.loading() || returning() === "oneWay"} onChange={both.set}>
          <View class="min-w-0 flex-1">
            <Txt>{t("add.link.both", { name: name() })}</Txt>
            <Txt size="small" tone="3">{bothHints[local.loading() ? "both" : returning()]()}</Txt>
          </View>
        </Checkbox>
      </If>
      <StatusLine status={errorStatus(problem(), { testID: "add-machine-error" })} multiline />
    </View>
  );
  const busy = () => checking() || connect.busy();
  return {
    body: () => (
      <View style={{ minHeight: formHeight() }}>
        <If when={making()} else={<If when={found()} else={paste()}>{(held) => review(held())}</If>}>
          <MakeLink ready={context.ready} />
        </If>
      </View>
    ),
    actions: () => (
      <If when={making()} else={
        <Button variant="solid" label={t("remote.pair.connect")} busy={busy()} disabled={busy() || !(found() || complete()) || local.loading()}
          onPress={submit} testID="add-machine-submit" />
      }>
        <If when={unreachableHere() && canOpenTailnet()} else={
          <If when={!issueComputerLink.busy() && !computerLink()}>
            <Button variant="solid" label={t("sharing.createAgain")} onPress={() => void issueComputerLink()} testID="add-machine-invite-again" />
          </If>
        }>
          <Button variant="solid" label={t("machines.enableTailnet")} onPress={() => void issueComputerLink(true)} testID="add-machine-open-tailnet" />
        </If>
      </If>
    ),
    back: () => {
      if (making()) return { label: t("remote.pair.back"), run: () => making.set(false) };
      if (!address().trim()) return undefined;
      if (checking()) return { label: t("common.cancel"), run: drop };
      return found() ? { label: t("remote.pair.back"), run: drop } : undefined;
    },
    holds: () => making() || checking() || found() !== null || address() !== given || code() !== "",
    submit,
  };
}

const bothHints: Record<ComputerAccess, () => string> = {
  both: () => t("add.link.bothHint"),
  enableTailnet: () => t("add.link.bothTailnet"),
  oneWay: () => t("machines.onlyHere"),
};
