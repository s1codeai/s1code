import { signal, View, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { Icon } from "../ui/Icon";
import { Txt } from "../ui/Txt";

export type ConfirmRequest = {
  title: string;
  target: { icon: "branch" | "chat" | "cloud" | "folder" | "laptop" | "terminal" | "web"; name: string };
  body: string;
  action: string;
  secondary?: string;
  destructive?: boolean;
};

export type ConfirmChoice = "accept" | "secondary" | "cancel";

type Pending = ConfirmRequest & { resolve: (choice: ConfirmChoice) => void };

const pending = signal<Pending | null>(null);

export function askChoice(request: ConfirmRequest): Promise<ConfirmChoice> {
  cancelPendingConfirmation();
  return new Promise((resolve) => pending.set({ ...request, resolve }));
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
  current?.resolve(choice);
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
      onSubmit={() => settle("accept")}
      onAlternate={() => { if (pending()?.secondary) settle("secondary"); }}
      actions={
        <>
          <If when={pending()?.secondary}>
            {(label) => <Button variant="outline" label={label()} wrap onPress={() => settle("secondary")} testID="confirm-secondary" />}
          </If>
          <Button
            variant={pending()?.destructive ? "danger" : "solid"}
            label={pending()?.action ?? ""}
            wrap
            keys={pending()?.destructive ? "mod+enter" : "enter"}
            buttonRef={(button) => { accept = button; }}
            onPress={() => settle("accept")}
            testID="confirm-accept"
          />
        </>
      }
    >
      <If when={pending()}>
        {(request) => (
          <View class="min-w-0 gap-1.5">
            <View class="min-w-0 flex-row items-center gap-1.5">
              <Icon name={request().target.icon} size={14} tone="3" />
              <If when={request().target.icon === "folder"} else={
                <Txt testID="confirm-target" weight="medium" lines={2} shrink>{request().target.name}</Txt>
              }>
                <Txt testID="confirm-target" weight="medium" grow lines={1} middle>{request().target.name}</Txt>
              </If>
            </View>
            <Txt testID="confirm-consequence" tone="2">{request().body}</Txt>
          </View>
        )}
      </If>
    </Dialog>
  );
}
