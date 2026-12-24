import { batch, signal, untracked } from "nsh";
import { t } from "nsh/i18n";
import { connectConfig } from "../../shared/connectConfig";
import { failureText } from "../../shared/failures";
import { reportAsync } from "../../shared/feedback";
import { latest } from "../../lib/reactive";
import { beginConnectSignIn, cancelConnectSignIn, connectAccount, finishConnectSignIn, signOutConnect } from "../../store/connect";
import type { ConnectAccountView, ConnectSignInView, FailureCode } from "../../store/types";

const current = signal<ConnectAccountView | null>(null);
const attemptState = signal<ConnectSignInView | null>(null);
const failure = signal<string | null>(null);
const signing = signal(false);
const attempt = latest();
let loads = 0;

export const account = () => current();
export const signedIn = () => current()?.signedIn === true;
export const accountName = () => current()?.identity ?? t("connect.title");
export const signInAttempt = () => attemptState();
export const signInError = () => failure() ?? (current()?.error ? failureText(current()?.error) : null);

export function takeSignInError(): string | null {
  const text = untracked(signInError);
  failure.set(null);
  return text;
}

const signInFailure = (code: FailureCode | null | undefined) =>
  code === "connectSignedOut" ? t("connect.signInFailed") : failureText(code);

export async function refreshAccount(): Promise<void> {
  const mine = ++loads;
  const next = await connectAccount().catch(() => null);
  if (mine === loads) current.set(next);
}

const settle = (problem: string | null) => batch(() => {
  signing.set(false);
  attemptState.set(null);
  failure.set(problem);
});

async function start() {
  if (untracked(signing)) return;
  const live = attempt();
  settle(null);
  signing.set(true);
  try {
    const config = connectConfig();
    const started = await beginConnectSignIn(config.relay, config.clerk, config.clientId);
    if (!live()) {
      if (started.attemptId != null) cancelConnectSignIn(started.attemptId);
      return;
    }
    if (started.error || started.attemptId == null) return settle(signInFailure(started.error));
    attemptState.set(started);
    const finished = await finishConnectSignIn(started.attemptId);
    if (finished.ok) await refreshAccount();
    if (live()) settle(finished.ok ? null : signInFailure(finished.code));
  } catch {
    if (live()) settle(failureText(null));
  }
}

export const signIn = Object.assign(start, { busy: () => signing() });

export function cancelSignIn() {
  const held = untracked(attemptState);
  attempt();
  if (held?.attemptId != null) cancelConnectSignIn(held.attemptId);
  settle(null);
}

export function signOut() {
  reportAsync(signOutConnect().then(async (result) => {
    await refreshAccount();
    return result;
  }));
}
