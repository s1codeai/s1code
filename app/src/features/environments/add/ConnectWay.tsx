import { cleanup, computed, Scroll, signal, untracked, View, type Signal } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../../lib/reactive";
import { CopyIconButton } from "../../../shared/CopyButton";
import { isUnlinked } from "../../../shared/connection";
import { failureText } from "../../../shared/failures";
import { isOnline, LOCAL, remoteEnvironments } from "../../../store/session";
import type { ConnectHostRequestView, EnvironmentView } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { Checkbox } from "../../../ui/Checkbox";
import { DialogField } from "../../../ui/Dialog";
import { Glyph } from "../../../ui/Glyph";
import { isNarrow } from "../../../ui/layout";
import { scrollbarTheme } from "../../../ui/scrollbar";
import { SettingCard, SettingRow } from "../../../ui/Setting";
import { errorStatus, StatusLine } from "../../../ui/Status";
import { valueFrame } from "../../../ui/styles";
import { Txt } from "../../../ui/Txt";
import { awaitMachine, HostRequestRows, SignInProgress, useHostRequests } from "../Account";
import { accountMachines, machinesNotAdded, useAccountMachines } from "../accountMachines";
import { accountName, cancelSignIn, signedIn, signIn, signInError, takeSignInError } from "../accountState";
import { CloudRow } from "../CloudRow";
import { connectHostState, linkSwitch } from "../connectHost";
import { localEnvironmentAvailable } from "../LocalEnvironment";
import { environmentStatus } from "../presentation";
import { Numbered } from "./Steps";
import { formHeight, type WayContext, type WayView } from "./way";

const arrivalsHeight = 90;
const narrowArrivalsHeight = 128;
const INSTALLER = "https://github.com/s1codeai/s1code/releases/latest/download/install.sh";

const command = () => {
  const name = accountName();
  return `curl -fsSL ${INSTALLER} | sh -s -- --for ${name.includes("@") ? name : "you@example.com"}`;
};

function SignedOut(props: { share?: Signal<boolean>; problem?: string | null }) {
  cleanup(takeSignInError);
  return (
    <View class="gap-3 pt-1" testID="add-machine-signed-out">
      <If when={signIn.busy()} else={
        <>
          <Numbered items={[t("add.connect.first"), t("add.connect.second"), t("add.connect.third")]} />
          <If when={props.share}>
            {(share) => (
              <View class="pl-0.5">
                <Checkbox testID="add-machine-share" label={t("add.connect.share")} checked={share()()} onChange={share().set}>
                  <Txt tone="2" shrink>{t("add.connect.share")}</Txt>
                </Checkbox>
              </View>
            )}
          </If>
        </>
      }>
        <SignInProgress />
      </If>
      <StatusLine status={errorStatus(props.problem ?? signInError(), { testID: "add-machine-error" })} multiline />
    </View>
  );
}

function JoiningRow(props: { env: EnvironmentView }) {
  const status = () => environmentStatus(props.env);
  return (
    <SettingRow title={props.env.label} testID={`add-machine-joining-${props.env.envId}`} detail={
      <View class="h-4.5 min-w-0 flex-row items-center gap-1">
        <Glyph kind={status().glyph} />
        <Txt size="small" tone={status().tone} lines={1} shrink>{status().text}</Txt>
      </View>
    } />
  );
}

function SignedIn(props: { joining: () => EnvironmentView[]; approved: (envId: string) => void; problem?: string | null }) {
  awaitMachine();
  const joins = useHostRequests();
  const requests = { ...joins, approve: (request: ConnectHostRequestView) => {
    props.approved(request.environmentId);
    joins.approve(request);
  } };
  useAccountMachines();
  const missing = () => machinesNotAdded().filter((env) => !requests.covers(env.envId));
  const listProblem = () => {
    const code = requests.error() ?? accountMachines()?.error;
    return code ? failureText(code) : undefined;
  };
  const problem = () => props.problem ?? listProblem();
  const joining = () => props.joining().filter((env) => !requests.covers(env.envId));
  const waiting = () => requests.visible().length === 0 && missing().length === 0 && joining().length === 0;
  const arrivals = () => (
    <>
      <If when={waiting()} else={
        <SettingCard>
          <HostRequestRows requests={requests} />
          <Each of={missing()} key={(env) => env.envId}>{(env) => <CloudRow env={env()} />}</Each>
          <Each of={joining()} key={(env) => env.envId}>{(env) => <JoiningRow env={env()} />}</Each>
        </SettingCard>
      }>
        <If when={!problem()}>
          <View class="h-7 flex-row items-center gap-2" testID="add-machine-waiting">
            <Glyph kind="spin" />
            <Txt tone="3">{t("add.connect.waiting")}</Txt>
          </View>
        </If>
      </If>
      <If when={problem()}>
        {(text) => <View class="py-1.5"><StatusLine status={errorStatus(text(), { testID: "add-machine-error" })} multiline /></View>}
      </If>
    </>
  );
  return (
    <View class="gap-2" testID="add-machine-account">
      <DialogField label={t("add.connect.computer")}>
        <Txt tone="2" shrink>{t("add.connect.computerHint")}</Txt>
      </DialogField>
      <DialogField label={t("add.connect.server")} hint={t("add.connect.serverHint")}>
        <View class={`min-w-0 flex-1 ${valueFrame}`}>
          <View class="min-w-0 flex-1"><Txt size="code" tone="2" lines={1} middle testID="add-machine-command">{command()}</Txt></View>
          <CopyIconButton size="small" label={t("settings.env.copy")} text={command} testID="add-machine-command-copy" />
        </View>
      </DialogField>
      <If when={isNarrow()} else={<Scroll scrollbar={scrollbarTheme} style={{ height: arrivalsHeight }}>{arrivals()}</Scroll>}>
        <View style={{ minHeight: narrowArrivalsHeight }}>{arrivals()}</View>
      </If>
    </View>
  );
}

export function connectWay(context: WayContext): WayView {
  const known = new Set(untracked(remoteEnvironments).filter((env) => !isUnlinked(env)).map((env) => env.envId));
  const approved = signal<readonly string[]>([]);
  const overConnect = () => remoteEnvironments().filter((env) => env.routes.some((route) => route.connect) && !isUnlinked(env));
  const arriving = () => overConnect().filter((env) => !known.has(env.envId));
  const arrived = computed(() => context.active() && signedIn()
    ? overConnect().find((env) => (!known.has(env.envId) || approved().includes(env.envId)) && isOnline(env.envId))?.envId : undefined);
  watch(arrived, (envId) => { if (envId) context.ready({ envId }); });
  const share = signal(true);
  const host = connectHostState(() => LOCAL);
  const link = linkSwitch(() => LOCAL, host);
  const shareable = () => localEnvironmentAvailable() && host.view()?.canLink === true && !link.linked();
  const starting = () => signIn.busy() || link.toggle.busy();
  const submit = () => {
    if (signedIn() || starting()) return;
    if (shareable() && share()) void link.toggle(true);
    else void signIn();
  };
  return {
    body: () => <View style={{ minHeight: formHeight() }}><If when={signedIn()} else={<SignedOut share={shareable() ? share : undefined} problem={link.problem()} />}><SignedIn joining={arriving} approved={(envId) => approved.update((all) => [...all, envId])} problem={link.problem()} /></If></View>,
    actions: () => (
      <If when={!signedIn()}>
        <Button variant="solid" label={t("connect.signIn")} busy={starting()} disabled={starting()} onPress={submit} testID="add-machine-sign-in" />
      </If>
    ),
    back: () => signIn.busy() ? { label: t("common.cancel"), run: cancelSignIn } : undefined,
    dismiss: () => signedIn() ? t("common.close") : undefined,
    holds: starting,
    submit,
  };
}
