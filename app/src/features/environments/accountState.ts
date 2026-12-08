import { signal, untracked } from "nsh";
import { t } from "nsh/i18n";
import { connectConfig } from "../../shared/connectConfig";
import { failureText } from "../../shared/failures";
import { reportAsync } from "../../shared/feedback";
import { task } from "../../lib/reactive";
import { beginConnectSignIn, cancelConnectSignIn, connectAccount, finishConnectSignIn, signOutConnect } from "../../store/connect";
import type { ConnectAccountView, ConnectSignInView, FailureCode } from "../../store/types";

const current = signal<ConnectAccountView | null>(null);
const attemptState = signal<ConnectSignInView | null>(null);
const failure = signal<string | null>(null);
const freshAccount = signal<string | null>(null);
let loads = 0;

export const account = () => current();
export const signedIn = () => current()?.signedIn === true;
export const accountName = () => current()?.identity ?? t("connect.title");
export const signInAttempt = () => attemptState();
export const signInError = () => failure();
export const freshSignIn = () => freshAccount();
export const dismissFreshSignIn = () => freshAccount.set(null);

const signInFailure = (code: FailureCode | null | undefined) =>
  code === "remoteAuthentication" ? t("connect.signInFailed") : failureText(code);

export async function refreshAccount(): Promise<void> {
  const mine = ++loads;
  const next = await connectAccount().catch(() => null);
  if (mine === loads) current.set(next);
}

export const signIn = task(async () => {
  failure.set(null);
  try {
    const config = connectConfig();
    const started = await beginConnectSignIn(config.relay, config.clerk, config.clientId);
    if (started.error || started.attemptId == null) {
      failure.set(signInFailure(started.error));
      return;
    }
    attemptState.set(started);
    const finished = await finishConnectSignIn(started.attemptId);
    if (untracked(attemptState)?.attemptId !== started.attemptId) return;
    attemptState.set(null);
    if (!finished.ok) {
      failure.set(signInFailure(finished.code));
      return;
    }
    await refreshAccount();
    if (untracked(signedIn)) freshAccount.set(untracked(accountName));
  } catch {
    attemptState.set(null);
    failure.set(failureText(null));
  }
});

export function cancelSignIn() {
  const attempt = untracked(attemptState);
  if (attempt?.attemptId != null) cancelConnectSignIn(attempt.attemptId);
  attemptState.set(null);
}

export function signOut() {
  reportAsync(signOutConnect().then(async (result) => {
    freshAccount.set(null);
    await refreshAccount();
    return result;
  }));
}
