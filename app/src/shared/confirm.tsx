import { signal, View, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { Icon } from "../ui/Icon";
import { MiddleTxt, Txt } from "../ui/Txt";

export type ConfirmRequest = {
  title: string;
  target: { icon: "branch" | "chat" | "folder" | "terminal"; name: string };
  body: string;
  action: string;
  secondary?: string;
  destructive?: boolean;
};

export type ConfirmChoice = "accept" | "secondary" | "cancel";

type Pending = ConfirmRequest & { resolve: (choice: ConfirmChoice) => void };

const pending = signal<Pending | null>(null);

export function askChoice(request: ConfirmRequest): Promise<ConfirmChoice> {
  pending()?.resolve("cancel");
  return new Promise((resolve) => pending.set({ ...request, resolve }));
}

export async function askConfirm(request: ConfirmRequest): Promise<boolean> {
  return (await askChoice(request)) === "accept";
}

export async function confirmIf(enabled: boolean, request: ConfirmRequest): Promise<boolean> {
  return enabled ? askConfirm(request) : true;
}

function settle(choice: ConfirmChoice) {
  const current = pending();
  pending.set(null);
  current?.resolve(choice);
}

export function ConfirmHost() {
  let cancel: ViewRef | undefined;
  return (
    <Dialog
      testID="confirm-dialog"
      open={pending() !== null}
      title={pending()?.title ?? ""}
      closeLabel={t("common.close")}
      onOpen={() => cancel?.focus()}
      onOpenChange={(open) => {
        if (!open) settle("cancel");
      }}
      wrapActions
      actions={
        <>
          <Button variant="outline" buttonRef={(button) => { cancel = button; }} label={t("common.cancel")} onPress={() => settle("cancel")} testID="confirm-cancel" />
          <If when={pending()?.secondary}>
            {(label) => <Button variant="outline" label={label()} wrap onPress={() => settle("secondary")} testID="confirm-secondary" />}
          </If>
          <Button
            variant={pending()?.destructive ? "danger" : "solid"}
            label={pending()?.action ?? ""}
            wrap
            onPress={() => settle("accept")}
            testID="confirm-accept"
          />
        </>
      }
    >
      <If when={pending()}>
        {(request) => (
          <View class="flex-row items-start gap-2.5 rounded-xl border border-line-1 bg-surface-1 p-3">
            <View class="h-5 w-4 shrink-0 items-center justify-center">
              <Icon name={request().target.icon} size={16} tone="3" />
            </View>
            <View class="min-w-0 flex-1 gap-1">
              <If when={request().target.icon === "folder"} else={
              <Txt testID="confirm-target" size="title" weight="medium">{request().target.name}</Txt>
            }>
              <MiddleTxt testID="confirm-target" size="title" weight="medium" value={request().target.name} />
            </If>
              <Txt testID="confirm-consequence" tone="3">{request().body}</Txt>
            </View>
          </View>
        )}
      </If>
    </Dialog>
  );
}
