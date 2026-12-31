import { signal, View, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { logShownFailure } from "../lib/problems";
import type { ActionResult } from "../store/types";
import { Button } from "../ui/Button";
import { Checkbox } from "../ui/Checkbox";
import { Dialog } from "../ui/Dialog";
import { pressedSlot, type FailureSlot } from "../ui/failure";
import { Icon } from "../ui/Icon";
import { errorStatus, StatusLine } from "../ui/Status";
import { Txt } from "../ui/Txt";
import { failureText } from "./failures";
import { report, type FailureWording } from "./feedback";

export type ConfirmRequest = {
  title: string;
  target?: { icon: "branch" | "chat" | "cloud" | "folder" | "laptop" | "pull-request" | "terminal" | "web"; name: string };
  body: string;
  action: string;
  secondary?: string;
  option?: { label: string; checked: boolean };
  destructive?: boolean;
  atOnce?: boolean;
};

export type ConfirmChoice = "accept" | "secondary" | "cancel";

type Decision = Exclude<ConfirmChoice, "cancel">;

export type ConfirmedRun = (choice: Decision, option: boolean) => Promise<ActionResult>;

type Pending = ConfirmRequest & { resolve: (choice: ConfirmChoice) => void; run?: ConfirmedRun; wording: FailureWording; slot: FailureSlot | null };

const pending = signal<Pending | null>(null);
const option = signal(false);
const running = signal<Decision | null>(null);
const refusal = signal<{ text: () => string } | null>(null);

export function askChoice(request: ConfirmRequest): Promise<ConfirmChoice> {
  return ask(request);
}

export function confirmAndRun(request: ConfirmRequest, run: ConfirmedRun, wording: FailureWording = failureText): Promise<ConfirmChoice> {
  return ask(request, run, wording);
}

export async function confirmAndRunIf(enabled: boolean, request: ConfirmRequest, run: ConfirmedRun, wording: FailureWording = failureText): Promise<ConfirmChoice> {
  if (enabled) return confirmAndRun(request, run, wording);
  const slot = pressedSlot();
  const result = await run("accept", request.option?.checked ?? false).catch((error: unknown): ActionResult => {
    logShownFailure("Action failed", error);
    return { ok: false };
  });
  report(result, wording, slot);
  return result.ok ? "accept" : "cancel";
}

function ask(request: ConfirmRequest, run?: ConfirmedRun, wording: FailureWording = failureText): Promise<ConfirmChoice> {
  const slot = pressedSlot();
  cancelPendingConfirmation();
  option.set(request.option?.checked ?? false);
  return new Promise((resolve) => pending.set({ ...request, resolve, run, wording, slot }));
}

export async function askConfirm(request: ConfirmRequest): Promise<boolean> {
  return (await askChoice(request)) === "accept";
}

export async function confirmIf(enabled: boolean, request: ConfirmRequest): Promise<boolean> {
  return enabled ? askConfirm(request) : true;
}

export function cancelPendingConfirmation() {
  if (pending()) settle("cancel");
}

function settle(choice: ConfirmChoice) {
  const current = pending();
  pending.set(null);
  running.set(null);
  refusal.set(null);
  current?.resolve(choice);
}

async function decide(choice: Decision) {
  const current = pending();
  if (!current || running()) return;
  if (!current.run) return settle(choice);
  refusal.set(null);
  running.set(choice);
  const answer = current.run(choice, option()).catch((error: unknown): ActionResult => {
    logShownFailure("Confirmed action failed", error);
    return { ok: false };
  });
  if (current.atOnce) settle(choice);
  const result = await answer;
  if (pending() !== current) return report(result, current.wording, current.slot);
  if (result.ok) return settle(choice);
  running.set(null);
  refusal.set({ text: () => current.wording(result.code, result.detail) });
}

export function ConfirmHost() {
  let cancel: ViewRef | undefined;
  let accept: ViewRef | undefined;
  return (
    <Dialog
      testID="confirm-dialog"
      open={pending() !== null}
      title={pending()?.title ?? ""}
      dismissLabel={t("common.cancel")}
      dismissTestID="confirm-cancel"
      dismissRef={(button) => { cancel = button; }}
      onOpen={() => (pending()?.destructive ? cancel : accept)?.focus()}
      onOpenChange={(open) => {
        if (!open) settle("cancel");
      }}
      onSubmit={() => void decide("accept")}
      onAlternate={() => { if (pending()?.secondary) void decide("secondary"); }}
      status={refusal() ? <StatusLine status={errorStatus(refusal()?.text(), { testID: "confirm-refusal" })} multiline /> : undefined}
      actions={
        <>
          <If when={pending()?.secondary}>
            {(label) => (
              <Button variant="outline" label={label()} wrap busy={running() === "secondary"} disabled={running() !== null}
                onPress={() => void decide("secondary")} testID="confirm-secondary" />
            )}
          </If>
          <Button
            variant={pending()?.destructive ? "danger" : "solid"}
            label={pending()?.action ?? ""}
            wrap
            keys={pending()?.destructive ? "mod+enter" : "enter"}
            busy={running() === "accept"}
            disabled={running() !== null}
            buttonRef={(button) => { accept = button; }}
            onPress={() => void decide("accept")}
            testID="confirm-accept"
          />
        </>
      }
    >
      <If when={pending()}>
        {(request) => (
          <View class="min-w-0 gap-1.5">
            <If when={request().target}>
              {(target) => (
                <View class="min-w-0 flex-row items-center gap-1.5">
                  <Icon name={target().icon} size={14} tone="3" />
                  <If when={target().icon === "folder"} else={
                    <Txt testID="confirm-target" weight="medium" lines={2} shrink>{target().name}</Txt>
                  }>
                    <Txt testID="confirm-target" weight="medium" grow lines={1} middle>{target().name}</Txt>
                  </If>
                </View>
              )}
            </If>
            <Txt testID="confirm-consequence" tone="2">{request().body}</Txt>
            <If when={request().option}>
              {(offered) => (
                <View class="pt-1.5">
                  <Checkbox testID="confirm-option" checked={option()} disabled={running() !== null} label={offered().label} onChange={option.set}>
                    <Txt tone="2" shrink>{offered().label}</Txt>
                  </Checkbox>
                </View>
              )}
            </If>
          </View>
        )}
      </If>
    </Dialog>
  );
}
