import { openUrl, resource, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatDuration } from "../../i18n/format";
import { askConfirm } from "../../shared/confirm";
import { connectConfig, connectConfigured } from "../../shared/connectConfig";
import { copyText, reportAsync } from "../../shared/feedback";
import { failureText } from "../../shared/failures";
import {
  beginConnectSignIn,
  cancelConnectSignIn,
  connectAccount,
  connectEnvironment,
  finishConnectSignIn,
  listConnectEnvironments,
  signOutConnect,
  unlinkDiscoveredEnvironment,
} from "../../store/connect";
import type { ActionResult, ConnectEnvironmentView, ConnectSignInView, FailureCode } from "../../store/types";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { Menu, MenuIconTrigger, MenuItem } from "../../ui/Menu";
import { SettingGroup } from "../../ui/Setting";
import { Txt } from "../../ui/Txt";
import { Row, settingText, type SettingEntry } from "../settings/rows";
import { defaultDeviceName } from "./actions";

const connectRow = settingText("connect.title", { keywords: ["relay", "s1 connect", "remote", "sign in", "account"] });

export const connectRows: SettingEntry[] = [connectRow];

const revision = signal(0);

const relayHost = () => {
  const relay = connectConfig().relay;
  return URL.canParse(relay) ? new URL(relay).host : relay;
};

const signInFailure = (code: FailureCode | null | undefined) =>
  code === "remoteAuthentication" ? t("connect.signInFailed") : failureText(code);
const refresh = () => revision.update((value) => value + 1);

function SignInDialog(props: { attempt: ConnectSignInView | null; onClose: () => void }) {
  return (
    <Dialog
      testID="connect-sign-in"
      open={props.attempt !== null}
      title={t("connect.signInTitle")}
      closeLabel={t("common.close")}
      onOpen={() => {}}
      onOpenChange={(open) => {
        if (!open) props.onClose();
      }}
      actions={
        <>
          <Button label={t("common.cancel")} onPress={props.onClose} testID="connect-sign-in-cancel" />
          <If when={props.attempt?.verificationUrlComplete ?? props.attempt?.verificationUrl}>
            {(url) => <Button variant="solid" icon="external" label={t("connect.openSignIn")} onPress={() => void openUrl(url())} testID="connect-open" />}
          </If>
        </>
      }
    >
      <View class="gap-2">
        <Txt size="small" tone="3">{t("connect.signInHint")}</Txt>
        <If when={props.attempt?.userCode}>
          {(code) => (
            <View class="flex-row items-center gap-2 rounded-(--radius-row) bg-surface-1 px-2.5 py-2">
              <Txt testID="connect-code" size="title" weight="medium" grow>{code()}</Txt>
              <Button label={t("sharing.copyCode")} icon="copy" onPress={() => copyText(code())} />
            </View>
          )}
        </If>
        <If when={props.attempt?.verificationUrl}>
          {(url) => <Txt size="code" tone="3" lines={1} shrink>{url()}</Txt>}
        </If>
        <If when={props.attempt?.expiresAt}>
          {(expires) => <Txt size="small" tone="3">{t("connect.codeExpires", { duration: formatDuration(Math.max(0, expires() - Date.now())) })}</Txt>}
        </If>
      </View>
    </Dialog>
  );
}

function DiscoveredRow(props: { env: ConnectEnvironmentView }) {
  const busy = signal(false);
  const waiting = signal<string | null>(null);
  const error = signal<string | null>(null);
  const join = async () => {
    busy.set(true);
    error.set(null);
    try {
      const result: ActionResult = await connectEnvironment(props.env.envId, defaultDeviceName());
      if (result.ok) {
        waiting.set(null);
        refresh();
      } else if (result.code === "approvalPending") waiting.set(result.detail ?? "");
      else error.set(failureText(result.code));
    } catch {
      error.set(failureText(null));
    } finally {
      busy.set(false);
    }
  };
  const unlink = async () => {
    const accepted = await askConfirm({
      title: t("connect.unlinkTitle"),
      target: { icon: "cloud", name: props.env.label },
      body: t("connect.unlinkBody"),
      action: t("connect.unlink"),
      destructive: true,
    });
    if (accepted) reportAsync(unlinkDiscoveredEnvironment(props.env.envId).then((result) => {
      refresh();
      return result;
    }));
  };
  const state = () => {
    if (props.env.currentHost) return t("connect.thisMachine");
    return props.env.paired ? t("connect.added") : undefined;
  };
  return (
    <Row
      entry={settingText("connect.title", { scope: props.env.envId, label: props.env.label })}
      title={props.env.label}
      description={props.env.origin}
      testID={`connect-env-${props.env.envId}`}
      detail={
        <>
          <If when={waiting() !== null}>
            <Txt size="small" tone="warning" testID={`connect-env-waiting-${props.env.envId}`}>
              {waiting() ? t("connect.awaitingCode", { code: waiting() ?? "" }) : t("connect.awaiting")}
            </Txt>
          </If>
          <If when={error()}>
            {(message) => <Txt size="small" tone="destructive">{message()}</Txt>}
          </If>
        </>
      }
    >
      <If when={state()} else={
        <Button
          label={waiting() === null ? t("connect.connect") : t("connect.checkAgain")}
          busy={busy()}
          disabled={busy()}
          onPress={() => void join()}
          testID={`connect-env-join-${props.env.envId}`}
        />
      }>
        {(text) => <Txt size="small" tone="3">{text()}</Txt>}
      </If>
      <Menu label={t("remote.more")} align="end" width="narrow"
        trigger={<MenuIconTrigger icon="more" size={26} iconSize={16} label={t("remote.more")} testID={`connect-env-menu-${props.env.envId}`} />}>
        <MenuItem icon="trash" label={t("connect.unlink")} onSelect={() => void unlink()} />
      </Menu>
    </Row>
  );
}

export function ConnectSection() {
  const account = resource(() => revision(), () => connectAccount());
  const signedIn = () => !account.loading() && account()?.signedIn === true;
  const discovered = resource(() => (signedIn() ? revision() : null), (current) => (current === null ? Promise.resolve(null) : listConnectEnvironments()));
  const attempt = signal<ConnectSignInView | null>(null);
  const error = signal<string | null>(null);
  const busy = signal(false);
  const closeSignIn = () => {
    const current = attempt();
    if (current?.attemptId != null) cancelConnectSignIn(current.attemptId);
    attempt.set(null);
  };
  const signIn = async () => {
    busy.set(true);
    error.set(null);
    try {
      const config = connectConfig();
      const started = await beginConnectSignIn(config.relay, config.clerk, config.clientId);
      if (started.error || started.attemptId == null) {
        error.set(signInFailure(started.error));
        return;
      }
      attempt.set(started);
      const finished = await finishConnectSignIn(started.attemptId);
      if (attempt()?.attemptId !== started.attemptId) return;
      attempt.set(null);
      if (!finished.ok) error.set(signInFailure(finished.code));
      refresh();
    } catch {
      error.set(failureText(null));
    } finally {
      busy.set(false);
    }
  };
  const signOut = () => reportAsync(signOutConnect().then((result) => {
    refresh();
    return result;
  }));
  return (
    <SettingGroup label={t("connect.title")} testID="connect-section">
      <If
        when={signedIn() ? account() : undefined}
        else={
          <Row
            entry={connectRow}
            title={t("connect.title")}
            description={connectConfigured() ? t("connect.hint", { relay: relayHost() }) : t("connect.notConfigured")}
            detail={<If when={error()}>{(message) => <Txt size="small" tone="destructive" testID="connect-error">{message()}</Txt>}</If>}
            testID="connect-signed-out"
          >
            <Button
              variant="outline"
              label={t("connect.signIn")}
              busy={busy()}
              disabled={busy() || !connectConfigured()}
              onPress={() => void signIn()}
              testID="connect-sign-in-button"
            />
          </Row>
        }
      >
        {(current) => (
          <>
            <Row
              entry={connectRow}
              title={current().identity ?? t("connect.title")}
              description={current().relay ? t("connect.signedInVia", { relay: current().relay ?? "" }) : undefined}
              testID="connect-account"
            >
              <Button label={t("connect.refresh")} icon="refresh" onPress={refresh} testID="connect-refresh" />
              <Button label={t("connect.signOut")} onPress={signOut} testID="connect-sign-out" />
            </Row>
            <If when={discovered.loading() ? undefined : discovered()}>
              {(list) => (
                <If when={!list().error} else={<Row entry={connectRow} title={failureText(list().error)} />}>
                  <If when={list().environments.length > 0} else={<Row entry={connectRow} title={t("connect.none")} description={t("connect.noneHint")} />}>
                    <Each of={list().environments} key={(env) => env.envId}>
                      {(env) => <DiscoveredRow env={env()} />}
                    </Each>
                  </If>
                </If>
              )}
            </If>
          </>
        )}
      </If>
      <SignInDialog attempt={attempt()} onClose={closeSignIn} />
    </SettingGroup>
  );
}
