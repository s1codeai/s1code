import { cleanup, resource, signal, untracked, View, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { latest, watch } from "../../../lib/reactive";
import { nextFrame } from "../../../lib/timers";
import { joinDots } from "../../../i18n/format";
import { networkNames } from "../../../shared/connection";
import { failureText } from "../../../shared/failures";
import {
  answerSshPrompt, cancelPairing, cancelSshPreview, confirmPairing, onSshStage, previewSshPairing, sshHosts,
} from "../../../store/environments";
import { environmentOf, remoteEnvironments } from "../../../store/session";
import type { FailureCode, RouteNetwork, SshKind, SshPromptView, SshStage } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { Checkbox } from "../../../ui/Checkbox";
import { Chip } from "../../../ui/Chip";
import { DialogField, DialogNotice } from "../../../ui/Dialog";
import { errorStatus, StatusLine } from "../../../ui/Status";
import { TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { ownDeviceName } from "../actions";
import { addingPrompt } from "./sshPrompts";
import { Steps } from "./Steps";
import { formHeight, type WayContext, type WayView } from "./way";

const SUGGESTED_HOSTS = 4;
const DEFAULT_PORT = "22";

type Suggestion = { host: string; user?: string | null; label: string };

const carriers: Record<SshKind, RouteNetwork> = { mdns: "lan", tailscale: "tailnet" };

const stepOf: Record<SshStage, number> = { reaching: 0, checking: 1, installing: 1, starting: 1, connecting: 2 };

const stageDetails: Record<SshStage, () => string | undefined> = {
  reaching: () => undefined,
  checking: () => undefined,
  installing: () => t("add.ssh.downloading"),
  starting: () => t("add.ssh.starting"),
  connecting: () => undefined,
};

const problems: Partial<Record<FailureCode, () => string>> = {
  sshTarget: () => t("add.ssh.badAddress"),
  sshAuthentication: () => t("add.ssh.refused"),
  sshHostUnknown: () => t("add.ssh.notConfirmed"),
  sshHostChanged: () => t("add.ssh.notConfirmed"),
  remoteEndpointUnavailable: () => t("add.ssh.unreachable"),
  remoteTimeout: () => t("add.ssh.unreachable"),
};

const problemText = (code: FailureCode | null | undefined) => (code && problems[code]?.()) || failureText(code);

function savedLogins() {
  return new Set(remoteEnvironments().flatMap((env) =>
    env.routes.filter((route) => route.network === "ssh").map((route) => route.origin.replace(/^ssh:\/\//, ""))));
}

function IdentityQuestion(props: { prompt: SshPromptView }) {
  return (
    <DialogNotice tone={props.prompt.changed ? "error" : "neutral"} testID="add-machine-identity"
      title={props.prompt.changed ? t("add.ssh.identityChanged") : t("add.ssh.identityNew")}>
      <Txt size="small" tone="3">{props.prompt.changed ? t("add.ssh.identityChangedHint") : t("add.ssh.identityNewHint")}</Txt>
      <Txt size="code" tone="2" lines={1} middle>{props.prompt.fingerprint ?? ""}</Txt>
    </DialogNotice>
  );
}

export function sshWay(context: WayContext, start: { host?: string }): WayView {
  const given = (start.host ?? "").replace(/^ssh:\/\//, "");
  const host = signal(given);
  const port = signal("");
  const user = signal("");
  const password = signal("");
  const remember = signal(true);
  const problem = signal<string | null>(null);
  const started = signal<string | null>(null);
  const answered = signal<string | null>(null);
  const stage = signal<SshStage>("reaching");
  const attempt = latest();
  let confirming: string | null = null;
  let confirm: ViewRef | undefined;
  const hosts = resource(() => context.active(), sshHosts);
  const target = () => JSON.stringify([host().trim(), port().trim(), user().trim()]);
  const prompt = () => started() !== null && addingPrompt()?.id !== answered() ? addingPrompt() : undefined;
  const question = () => prompt()?.fingerprint ? prompt() : undefined;
  const asking = () => question() ? undefined : prompt();
  const working = () => started() !== null && !asking();
  const portError = () => port().trim() !== "" && (!/^\d+$/.test(port().trim()) || Number(port()) < 1 || Number(port()) > 65535);
  const complete = () => host().trim() !== "" && !portError();
  const reply = (id: string, value: string | null, keep: boolean) => {
    answered.set(id);
    answerSshPrompt(id, value, keep);
  };
  const stop = () => {
    attempt();
    if (untracked(started) !== null) cancelSshPreview();
    if (confirming) cancelPairing(confirming);
    confirming = null;
    started.set(null);
  };
  cleanup(stop);
  watch(() => started() !== null, (running) => running
    ? onSshStage((next) => { if (next) stage.set(next); })
    : undefined);
  watch(() => question()?.id, (id) => { if (id) nextFrame(() => confirm?.focus()); });
  watch(() => asking()?.id, (id) => {
    const asked = asking();
    if (!id || !asked) return;
    if (asked.attempt === 1 && password()) return reply(id, password(), remember());
    password.set("");
    problem.set(asked.attempt > 1 ? t("add.ssh.wrongPassword") : t("add.ssh.needsPassword"));
  });
  const run = async () => {
    stop();
    const live = attempt();
    const fail = (code: FailureCode | null | undefined) => {
      started.set(null);
      problem.set(problemText(code));
    };
    stage.set("reaching");
    started.set(target());
    const found = await previewSshPairing(host(), user(), port(), context.expected()).catch(() => null);
    if (!live()) {
      if (found?.attemptId) cancelPairing(found.attemptId);
      return;
    }
    if (!found?.attemptId) return fail(found?.code);
    confirming = found.attemptId;
    stage.set("connecting");
    const result = await confirmPairing(found.attemptId, ownDeviceName(), "oneWay").catch(() => null);
    if (!live()) return;
    confirming = null;
    if (!result?.id) return fail(result?.code);
    context.ready({ envId: result.id, name: found.label });
  };
  const submit = () => {
    const asked = question();
    if (asked) return reply(asked.id, "yes", false);
    if (working() || !complete()) return;
    const waiting = asking();
    problem.set(null);
    if (!waiting || started() !== target()) return void run();
    if (!password()) return problem.set(t("add.ssh.needsPassword"));
    reply(waiting.id, password(), remember());
  };
  const edit = (field: { set: (value: string) => void }) => (value: string) => {
    field.set(value);
    problem.set(null);
  };
  const suggestions = () => {
    const saved = savedLogins();
    const own = environmentOf(context.expected() ?? "")?.sshTargets ?? [];
    const named = (hosts() ?? []).filter((name) => !own.some((entry) => entry.host === name)).map((name): Suggestion => ({ host: name, label: name }));
    return [...own.map((entry): Suggestion => ({ host: entry.host, user: entry.username, label: joinDots([networkNames[carriers[entry.kind]](), entry.host]) })), ...named]
      .filter((entry) => !saved.has(entry.host)).slice(0, SUGGESTED_HOSTS);
  };
  const issue = () => portError() ? t("remote.ssh.portError") : problem();
  const form = () => (
    <View class="gap-2" testID="add-machine-ssh">
      <DialogField label={t("add.ssh.address")}>
        <TextField testID="add-machine-host" label={t("add.ssh.address")} placeholder={t("add.ssh.addressPlaceholder")} value={host()}
          width="full" autoFocus={!asking()} submitOnly onEdit={edit(host)} onCommit={submit} />
        <TextField testID="add-machine-port" label={t("remote.ssh.port")} placeholder={DEFAULT_PORT} value={port()} width="tiny" submitOnly
          onEdit={edit(port)} onCommit={submit} />
      </DialogField>
      <DialogField label={t("add.ssh.user")}>
        <TextField testID="add-machine-user" label={t("add.ssh.user")} placeholder={t("add.ssh.userPlaceholder")} value={user()} width="full" submitOnly
          onEdit={edit(user)} onCommit={submit} />
      </DialogField>
      <DialogField label={t("add.ssh.password")}>
        <TextField testID="add-machine-password" label={t("add.ssh.password")} placeholder={t("add.ssh.passwordPlaceholder")} value={password()}
          width="full" masked autoFocus={!!asking()} submitOnly onEdit={edit(password)} onCommit={submit} />
      </DialogField>
      <DialogField label="">
        <Checkbox testID="add-machine-remember" checked={remember()} label={t("add.ssh.remember")} onChange={remember.set}>
          <Txt size="small" tone="2" shrink>{t("add.ssh.remember")}</Txt>
        </Checkbox>
      </DialogField>
      <If when={issue()} else={
        <If when={suggestions().length > 0}>
          <DialogField label={t("add.ssh.known")}>
            <View class="h-6 min-w-0 flex-1 flex-row flex-wrap gap-1.5 overflow-hidden" testID="add-machine-hosts">
              <Each of={suggestions()} key={(entry) => entry.host}>
                {(entry) => <Chip label={entry().label} accessibilityLabel={entry().label}
                  onPress={() => { host.set(entry().host); user.set(entry().user ?? ""); port.set(""); problem.set(null); }} />}
              </Each>
            </View>
          </DialogField>
        </If>
      }>
        {(text) => <DialogField label=""><StatusLine status={errorStatus(text(), { testID: "add-machine-error" })} multiline /></DialogField>}
      </If>
    </View>
  );
  const steps = () => [
    { label: t("add.ssh.stepSignIn"), detail: host().trim() },
    { label: t("add.ssh.stepSetUp"), detail: stageDetails[stage()]() },
    { label: t("add.stepConnect") },
  ];
  return {
    body: () => (
      <View style={{ minHeight: formHeight() }}>
        <If when={working()} else={form()}>
          <View class="gap-3 pt-1">
            <Steps steps={steps()} current={stepOf[stage()]} waiting={!!question()} />
            <If when={question()}>{(asked) => <IdentityQuestion prompt={asked()} />}</If>
          </View>
        </If>
      </View>
    ),
    actions: () => (
      <Button variant="solid" label={question() ? t("add.ssh.confirmIdentity") : t("remote.pair.connect")} labels={[t("add.ssh.confirmIdentity"), t("remote.pair.connect")]} busy={working() && !question()}
        disabled={question() ? false : working() || !complete()} buttonRef={(button) => { confirm = button; }} onPress={submit} testID="add-machine-submit" />
    ),
    back: () => started() === null ? undefined : { label: t("common.cancel"), run: stop },
    holds: () => started() !== null || host() !== given || [user(), port(), password()].some(Boolean),
    submit,
  };
}
