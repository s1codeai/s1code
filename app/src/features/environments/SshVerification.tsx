import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { answerSshPrompt } from "../../store/environments";
import type { SshPromptView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Checkbox } from "../../ui/Checkbox";
import { Dialog } from "../../ui/Dialog";
import { TextField } from "../../ui/TextField";
import { StatusLine, errorStatus } from "../../ui/Status";
import { Txt } from "../../ui/Txt";
import { backgroundPrompts, followSshPrompts } from "./add/sshPrompts";

export function SshVerification(props: { prompt: SshPromptView; respond: (id: string, value: string | null, keep: boolean) => void }) {
  const value = signal("");
  const remember = signal(true);
  const finish = (answer: string | null) => {
    value.set("");
    props.respond(props.prompt.id, answer, remember());
  };
  const submit = () => {
    if (value()) finish(value());
  };
  return (
    <Dialog
      testID="ssh-verification"
      open
      title={t("remote.ssh.verify", { host: props.prompt.destination })}
      titleLines={2}
      dismissLabel={t("common.cancel")}
      dismissTestID="ssh-verification-cancel"
      onOpenChange={(open) => { if (!open) finish(null); }}
      actions={<Button variant="solid" label={t("remote.pair.connect")} disabled={!value()} onPress={submit} testID="ssh-verification-submit" />}
    >
      <View class="gap-2.5">
        <View class="flex-row">
          <TextField
            testID="ssh-verification-answer"
            label={t("add.ssh.password")}
            placeholder={t("add.ssh.password")}
            value={value()}
            width="full"
            masked
            autoFocus
            submitOnly
            onEdit={value.set}
            onCommit={submit}
          />
        </View>
        <Checkbox testID="ssh-verification-remember" checked={remember()} label={t("add.ssh.remember")} onChange={remember.set}>
          <Txt size="small" tone="2" shrink>{t("add.ssh.remember")}</Txt>
        </Checkbox>
        <StatusLine reserve status={errorStatus(props.prompt.attempt > 1 ? t("add.ssh.wrongPassword") : null)} />
      </View>
    </Dialog>
  );
}

export function SshVerificationHost() {
  followSshPrompts();
  return (
    <Each of={backgroundPrompts()} key={(prompt) => prompt.id}>
      {(prompt) => <SshVerification prompt={prompt()} respond={answerSshPrompt} />}
    </Each>
  );
}
