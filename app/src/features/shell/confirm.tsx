import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { Txt } from "../../ui/Txt";
import { Input as BaseInput } from "nsh/base";

export type ConfirmRequest = { title: string; body: string; action: string; destructive?: boolean };

type Pending = ConfirmRequest & { resolve: (ok: boolean) => void };

const pending = signal<Pending | null>(null);

export function askConfirm(request: ConfirmRequest): Promise<boolean> {
  pending()?.resolve(false);
  return new Promise((resolve) => pending.set({ ...request, resolve }));
}

export async function confirmIf(enabled: boolean, request: ConfirmRequest): Promise<boolean> {
  return enabled ? askConfirm(request) : true;
}

function settle(ok: boolean) {
  const current = pending();
  pending.set(null);
  current?.resolve(ok);
}

export function ConfirmHost() {
  return (
    <Dialog
      testID="confirm-dialog"
      open={pending() !== null}
      title={pending()?.title ?? ""}
      closeLabel={t("common.close")}
      onOpenChange={(open) => {
        if (!open) settle(false);
      }}
    >
      <View class="gap-4 px-1.5 pb-1">
        <Txt tone="2">{pending()?.body ?? ""}</Txt>
        <View class="flex-row justify-end gap-2">
          <Button variant="outline" label={t("common.cancel")} onPress={() => settle(false)} testID="confirm-cancel" />
          <Button
            variant={pending()?.destructive ? "danger" : "solid"}
            label={pending()?.action ?? ""}
            onPress={() => settle(true)}
            testID="confirm-accept"
          />
        </View>
      </View>
    </Dialog>
  );
}

export type PromptRequest = { title: string; value: string; placeholder?: string; action: string };

type PendingPrompt = PromptRequest & { resolve: (value: string | null) => void };

const prompt = signal<PendingPrompt | null>(null);
const promptDraft = signal("");

export function askText(request: PromptRequest): Promise<string | null> {
  prompt()?.resolve(null);
  promptDraft.set(request.value);
  return new Promise((resolve) => prompt.set({ ...request, resolve }));
}

function settlePrompt(accept: boolean) {
  const current = prompt();
  prompt.set(null);
  const value = promptDraft().trim();
  current?.resolve(accept && value ? value : null);
}

export function PromptHost() {
  return (
    <Dialog
      testID="prompt-dialog"
      open={prompt() !== null}
      title={prompt()?.title ?? ""}
      closeLabel={t("common.close")}
      onOpenChange={(open) => {
        if (!open) settlePrompt(false);
      }}
    >
      <View class="gap-4 px-1.5 pb-1">
        <BaseInput
          testID="prompt-input"
          value={promptDraft()}
          placeholder={prompt()?.placeholder ?? ""}
          accessibilityLabel={prompt()?.title ?? ""}
          autoFocus
          autoCorrect={false}
          submitBehavior="submit"
          onChange={({ value }) => promptDraft.set(value)}
          onSubmit={() => settlePrompt(true)}
          class="h-8 rounded-(--radius-row) border border-line-2 bg-raised px-2.5 text-[13px] text-fg-1 placeholder:text-fg-4 caret-fg-1 selection:bg-focus/25 focus:border-fg-4"
        />
        <View class="flex-row justify-end gap-2">
          <Button variant="outline" label={t("common.cancel")} onPress={() => settlePrompt(false)} testID="prompt-cancel" />
          <Button variant="solid" label={prompt()?.action ?? ""} disabled={!promptDraft().trim()} onPress={() => settlePrompt(true)} testID="prompt-accept" />
        </View>
      </View>
    </Dialog>
  );
}
