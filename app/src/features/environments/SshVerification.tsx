import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { answerSshPrompt, onSshPrompts } from "../../store/environments";
import type { SshPromptView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { TextField } from "../../ui/TextField";
import { StatusLine, errorStatus } from "../../ui/Status";
import { Txt } from "../../ui/Txt";
import { sshAvailable } from "./actions";

export function SshVerification(props: { prompt: SshPromptView; respond: (id: string, value: string | null) => void }) {
  const value = signal("");
  const finish = (answer: string | null) => {
    value.set("");
    props.respond(props.prompt.id, answer);
  };
  const submit = () => {
    if (value()) finish(value());
  };
  return (
    <Dialog
      testID="ssh-verification"
      open
      title={t("remote.ssh.verify")}
      dismissLabel={t("common.cancel")}
      dismissTestID="ssh-verification-cancel"
      onOpenChange={(open) => { if (!open) finish(null); }}
      actions={<Button variant="solid" label={t("remote.pair.continue")} disabled={!value()} onPress={submit} testID="ssh-verification-submit" />}
    >
      <View class="gap-2">
        <Txt tone="2" size="small">{t("remote.ssh.verifyHost", { host: props.prompt.destination })}</Txt>
        <TextField
          testID="ssh-verification-answer"
          label={t("remote.ssh.password")}
          placeholder={t("remote.ssh.password")}
          value={value()}
          width="full"
          masked
          autoFocus
          submitOnly
          onEdit={value.set}
          onCommit={submit}
        />
        <StatusLine status={errorStatus(props.prompt.attempt > 1 ? t("remote.ssh.rejected") : null)} hint={t("remote.ssh.private")} multiline />
      </View>
    </Dialog>
  );
}

export function SshVerificationHost() {
  const prompts = signal<SshPromptView[]>([]);
  watch(sshAvailable, (available) => available ? onSshPrompts(prompts.set) : undefined);
  return (
    <Each of={prompts()} key={(prompt) => prompt.id}>
      {(prompt) => <SshVerification prompt={prompt()} respond={answerSshPrompt} />}
    </Each>
  );
}
