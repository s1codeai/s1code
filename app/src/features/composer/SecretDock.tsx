import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { task } from "../../lib/reactive";
import { failureText } from "../../shared/failures";
import { secretReady } from "../../store/threads";
import type { ActionResult, ItemView, SecretInputView, SecretRequestView, SecretValueView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { errorStatus, StatusLine } from "../../ui/Status";
import { TextField } from "../../ui/TextField";
import { Txt } from "../../ui/Txt";
import { openWebLink } from "../thread/open";
import { scopedTestId, ThreadScopeContext } from "../thread/scope";
import { Frame } from "./Frame";

export type SecretDockProps = {
  item: ItemView;
  card: SecretRequestView;
  disabled: boolean;
  onSave: (values: SecretValueView[]) => Promise<ActionResult>;
  onDecline: () => Promise<ActionResult>;
};

export function pendingSecret(items: (ItemView | undefined)[]): ItemView | undefined {
  return items.find((value) => value?.secret?.status === "pending");
}

export function secretPrivacy(card: SecretRequestView): string {
  return card.file ? t("secret.privacyFile") : t("secret.privacyHidden");
}

export function secretNote(card: SecretRequestView): string {
  if (!card.file) return t("secret.noteHidden");
  return card.multiple ? t("secret.noteFiles") : t("secret.noteFile");
}

function inputLabel(input: SecretInputView): string {
  return input.optional ? t("secret.optional", { label: input.label }) : input.label;
}

function SecretField(props: { input: SecretInputView; labelled: boolean; value: string; disabled: boolean; onEdit: (value: string) => void; onSubmit: () => void }) {
  const revealed = signal(false);
  const label = () => inputLabel(props.input);
  return (
    <View class="min-w-0 gap-1">
      <If when={props.labelled}>
        <Txt size="small" tone="3" lines={1}>{label()}</Txt>
      </If>
      <View class="min-w-0 flex-row items-center gap-1">
        <TextField
          testID="secret-input"
          value={props.value}
          label={label()}
          placeholder={props.input.placeholder ?? (props.labelled ? "" : t("secret.placeholder"))}
          masked={props.input.masked && !revealed()}
          disabled={props.disabled}
          width="full"
          submitOnly
          onEdit={props.onEdit}
          onCommit={props.onSubmit}
        />
        <If when={props.input.masked}>
          <Button
            size="small"
            label={revealed() ? t("secret.hide") : t("secret.show")} labels={[t("secret.hide"), t("secret.show")]}
            accessibilityLabel={revealed() ? t("secret.hideLabel", { label: label() }) : t("secret.showLabel", { label: label() })}
            selected={revealed()}
            onPress={() => revealed.set(!revealed())}
            testID="secret-reveal"
          />
        </If>
      </View>
    </View>
  );
}

export const secretEntries = (card: SecretRequestView, values: Readonly<Record<string, string>>): SecretValueView[] =>
  card.inputs.map((input) => ({ key: input.key, value: values[input.key] ?? "" }));

export function SecretFields(props: {
  card: SecretRequestView;
  values: Readonly<Record<string, string>>;
  disabled: boolean;
  error?: string;
  onEdit: (key: string, value: string) => void;
  onSubmit: () => void;
}) {
  return (
    <>
      <If when={props.card.reason}>
        {(reason) => <Txt testID="secret-reason" size="small" tone="2">{reason()}</Txt>}
      </If>
      <Each of={props.card.inputs} key={(input) => input.key}>
        {(input) => (
          <SecretField
            input={input()}
            labelled={props.card.multiple}
            value={props.values[input().key] ?? ""}
            disabled={props.disabled}
            onEdit={(value) => props.onEdit(input().key, value)}
            onSubmit={props.onSubmit}
          />
        )}
      </Each>
      <StatusLine status={errorStatus(props.error, { testID: "secret-error" })} multiline />
    </>
  );
}

type SecretChoice = "save" | "decline";

export function SecretActions(props: { card: SecretRequestView; disabled: boolean; steady?: boolean; busy?: SecretChoice; ready: boolean; onSave: () => void; onDecline: () => void }) {
  return (
    <>
      <Button label={t("secret.decline")} busy={props.busy === "decline"} disabled={props.disabled} steady={props.steady} onPress={props.onDecline} testID="secret-decline" />
      <View class="min-w-0 flex-1 flex-row items-center justify-end">
        <If when={props.card.page}>
          {(page) => (
            <Button
              icon="external"
              wrap
              label={t("secret.open", { host: props.card.host ?? page() })}
              onPress={() => openWebLink(page())}
              testID="secret-open"
            />
          )}
        </If>
      </View>
      <Button variant="solid" label={t("secret.save")} busy={props.busy === "save"} disabled={props.disabled || !props.ready} steady={props.steady && props.ready} onPress={props.onSave} testID="secret-save" />
    </>
  );
}

export function SecretDock(props: SecretDockProps) {
  const scope = ThreadScopeContext();
  const values = signal<Record<string, string>>({});
  const error = signal<string>();
  const entries = computed(() => secretEntries(props.card, values()));
  const ready = computed(() => {
    const envId = scope.envId();
    const threadId = scope.threadId();
    return !!envId && !!threadId && secretReady(envId, threadId, props.item.itemId, entries());
  });
  const answer = task(async (action: () => Promise<ActionResult>) => {
    error.set(undefined);
    const result = await action().catch((): ActionResult => ({ ok: false }));
    if (!result.ok) error.set(result.code ? failureText(result.code) : t("secret.failed"));
  });
  const chosen = signal<SecretChoice>("save");
  const locked = () => props.disabled || answer.busy();
  const run = (choice: SecretChoice, action: () => Promise<ActionResult>) => {
    if (locked()) return;
    chosen.set(choice);
    void answer(action);
  };
  const save = () => {
    if (ready()) run("save", () => props.onSave(entries()));
  };
  const edit = (key: string, value: string) => {
    values.set({ ...values(), [key]: value });
    error.set(undefined);
  };
  return (
    <Frame kind="dock-flush" testID={scopedTestId(scope, "secret-dock")}>
      <View class="min-h-9 flex-row items-center gap-2 px-3 pt-1">
        <View class="size-3.5 shrink-0 items-center justify-center"><Icon name="shield" size={14} tone="3" /></View>
        <Txt testID="secret-label" weight="medium" lines={1} grow>{props.card.label}</Txt>
        <View class="max-w-[50%] shrink" accessibilityLabel={secretNote(props.card)}>
          <Txt testID="secret-privacy" size="small" tone="3" lines={1}>{secretPrivacy(props.card)}</Txt>
        </View>
      </View>
      <View class="min-w-0 gap-2 pb-2.5 pl-8.5 pr-3">
        <SecretFields card={props.card} values={values()} disabled={locked()} error={error()} onEdit={edit} onSubmit={save} />
      </View>
      <View class="flex-row items-center gap-1.5 border-t border-line-1 p-1.75">
        <SecretActions card={props.card} disabled={locked()} busy={answer.busy() ? chosen() : undefined} ready={ready()} onSave={save} onDecline={() => run("decline", props.onDecline)} />
      </View>
    </Frame>
  );
}
