import { signal } from "nsh";
import { t } from "nsh/i18n";
import { task } from "../../../lib/reactive";
import { failureText } from "../../../shared/failures";
import { noticeFailed, pairedNotice } from "../../../shared/notices";
import { hostAccess, inviteComputer, setTailnetAccess, waitForComputer } from "../../../store/environments";
import { environmentOf, LOCAL } from "../../../store/session";
import type { ActionResult, HostAccessView, IssuedPairingLink } from "../../../store/types";
import { openMachine } from "../../settings/navigation";
import { finishComputerSetup } from "../../welcome/visit";
import { refreshAccess } from "../accessRevision";

const current = signal<IssuedPairingLink | null>(null);
const access = signal<HostAccessView | null>(null);
const failure = signal<string | null>(null);
const answer = signal<ActionResult | null>(null);

export const computerLinkShown = signal(false);
export const computerLink = () => answer() ? null : current();
export const computerAnswer = () => answer();
export const computerLinkError = () => failure();
export const unreachableHere = () => !!access() && !access()?.computerOrigin && !current();
export const canOpenTailnet = () => access()?.tailnetAccess != null;

async function receive(id: string) {
  const result = await waitForComputer(id).catch((): ActionResult => ({ ok: false }));
  if (current()?.id !== id) return;
  refreshAccess();
  answer.set(result);
  const env = result.id;
  if (result.ok && env) finishComputerSetup();
  if (computerLinkShown()) return;
  if (result.ok && env) pairedNotice(environmentOf(env)?.label ?? t("env.remote"), () => openMachine(env));
  else if (!result.ok && result.code !== "permissionExpired") noticeFailed(() => t("machines.returnFailed"));
}

export const issueComputerLink = task(async (openTailnet = false) => {
  failure.set(null);
  answer.set(null);
  current.set(null);
  access.set(null);
  try {
    if (openTailnet) {
      const changed = await setTailnetAccess(LOCAL, true);
      refreshAccess();
      if (!changed.ok) return failure.set(failureText(changed.code));
    }
    const view = await hostAccess(LOCAL);
    if (view.error) return failure.set(failureText(view.error));
    access.set(view);
    if (!view.computerOrigin) return;
    const next = await inviteComputer();
    if (next.error || !next.id) return failure.set(failureText(next.error));
    current.set(next);
    refreshAccess();
    void receive(next.id);
  } catch {
    failure.set(failureText(null));
  }
});
