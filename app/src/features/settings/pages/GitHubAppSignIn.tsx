import { openUrl, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatClock } from "../../../i18n/format";
import { task } from "../../../lib/reactive";
import { failureText } from "../../../shared/failures";
import { copyText, report, reportAsync } from "../../../shared/feedback";
import { corner } from "../../../ui/control";
import { pressedSlot } from "../../../ui/failure";
import { hasPermission } from "../../../store/session";
import { cancelGitHubAppSignIn, startGitHubAppSignIn, waitGitHubAppSignIn } from "../../../store/settings";
import type { AppDevicePromptView, AppSignInFailure, AppSignInView } from "../../../store/types";
import { Glyph } from "../../../ui/Glyph";
import { Button } from "../../../ui/Button";
import { RowEnd } from "../../../ui/Setting";
import { Txt } from "../../../ui/Txt";
import { errorStatus } from "../../../ui/Status";
import { Row, settingText, type SettingEntry } from "../rows";
import { CopyButton } from "../../../shared/CopyButton";

export const githubAppEntry = settingText("settings.githubApp.name", { aliases: ["settings.githubApp.signIn"], keywords: ["GitHub", "device code"] });
export const githubAppInstallUrl = "https://github.com/apps/s1code-app/installations/new";

const signInErrors: Record<AppSignInFailure, () => string> = {
  unsupported: () => t("settings.githubApp.unsupported"),
  notStarted: () => t("settings.githubApp.notStarted"),
  cancelled: () => t("settings.githubApp.cancelled"),
  denied: () => t("settings.githubApp.denied"),
  expired: () => t("settings.githubApp.expired"),
  failed: () => t("settings.githubApp.failed"),
};

function signInError(result: AppSignInView) {
  return result.reason ? signInErrors[result.reason]() : failureText(result.error);
}

function DevicePrompt(props: { prompt: AppDevicePromptView }) {
  const expires = () => formatClock(props.prompt.expiresAt, "24h");
  const cells = () => Array.from(props.prompt.userCode, (character, index) => ({ character, index }));
  return (
    <View testID="github-app-device-prompt" class="gap-2">
      <View class="flex-row flex-wrap items-center gap-2">
        <View testID="github-app-device-code" accessibilityLabel={props.prompt.userCode} class="flex-row items-center gap-0.5">
          <Each of={cells()} key={(cell) => cell.index}>
            {(cell) => <View class={`min-w-2.5 items-center justify-center ${corner.compact}`}
              classList={{ "h-7 w-6 bg-surface-3": cell().character !== "-" }}>
              <Txt size="code" weight="semibold">{cell().character}</Txt>
            </View>}
          </Each>
        </View>
        <CopyButton label={t("settings.githubApp.copyCode")} text={() => props.prompt.userCode} />
        <Button icon="external" label={t("settings.githubApp.openGitHub")} onPress={() => {
          copyText(props.prompt.userCode, null);
          void openUrl(props.prompt.verificationUri);
        }} />
      </View>
      <Txt size="small" tone="3">{t("settings.githubApp.expires", { time: expires() })}</Txt>
    </View>
  );
}

export function GitHubAppSignIn(props: { envId: string; entry: SettingEntry; signedIn: boolean; account?: string | null; onChanged: () => void }) {
  const prompt = signal<AppDevicePromptView | null>(null);
  const error = signal<AppSignInView | null>(null);
  const leaving = signal(false);
  const failure = () => {
    const value = error();
    return value ? signInError(value) : null;
  };
  const start = task(async () => {
    error.set(null);
    const envId = props.envId;
    const result = await startGitHubAppSignIn(envId);
    if (!result.prompt) {
      error.set(result);
      return;
    }
    prompt.set(result.prompt);
    const completed = await waitGitHubAppSignIn(envId);
    prompt.set(null);
    if (!completed.account && completed.reason !== "cancelled") error.set(completed);
    if (completed.reason !== "cancelled") props.onChanged();
  });
  const cancel = () => {
    const shown = prompt();
    prompt.set(null);
    leaving.set(true);
    return reportAsync(cancelGitHubAppSignIn(props.envId, false).then((result) => {
      leaving.set(false);
      if (!result.ok && start.busy()) prompt.set(shown);
      return result;
    }));
  };
  const signOut = task(async () => {
    const slot = pressedSlot();
    const result = await cancelGitHubAppSignIn(props.envId, true);
    if (result.ok) props.onChanged();
    else report(result, failureText, slot);
  });
  const summary = () => {
    if (props.signedIn) {
      return props.account
        ? t("settings.githubApp.signedInAs", { account: props.account })
        : t("settings.sourceControl.signedIn");
    }
    return prompt()
      ? t("settings.githubApp.approve")
      : t("settings.githubApp.rateLimit");
  };
  return (
    <Row entry={props.entry} title={githubAppEntry.label()} testID="settings-github-app" description={summary()}
      status={errorStatus(failure(), { testID: "github-app-error" })} detail={
      <View class="gap-2">
        <If when={prompt()}>{(value) => <DevicePrompt prompt={value()} />}</If>
        <If when={props.signedIn}>
          <View class="flex-row items-center gap-1">
            <Glyph kind="success" />
            <Txt size="small" tone="3" testID="github-app-access-status">{t("settings.githubApp.installationScope")}</Txt>
          </View>
          <View class="flex-row flex-wrap gap-2">
            <Button icon="external" label={t("settings.githubApp.install")} onPress={() => void openUrl(githubAppInstallUrl)} />
            <Button icon="external" label={t("settings.githubApp.manage")} onPress={() => void openUrl("https://github.com/settings/apps/authorizations")} />
          </View>
        </If>
      </View>
    }>
      <RowEnd>
        <If when={props.signedIn} else={
          <If when={prompt()} else={
            <Button testID="github-app-sign-in" label={error() ? t("settings.githubApp.retry") : t("settings.githubApp.signIn")} labels={[t("settings.githubApp.retry"), t("settings.githubApp.signIn")]}
              disabled={!hasPermission(props.envId, "settingsWrite")} busy={start.busy() && !leaving()} onPress={() => void start()} />
          }>
            <Button testID="github-app-cancel" label={t("common.cancel")} onPress={() => void cancel()} />
          </If>
        }>
          <Button testID="github-app-sign-out" label={t("settings.githubApp.signOut")} disabled={!hasPermission(props.envId, "settingsWrite")} busy={signOut.busy()} onPress={() => void signOut()} />
        </If>
      </RowEnd>
    </Row>
  );
}
