import { computed, resource, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { task } from "../../../lib/reactive";
import { confirmAndRun } from "../../../shared/confirm";
import { failureText } from "../../../shared/failures";
import { CopyButton } from "../../../shared/CopyButton";
import { report } from "../../../shared/feedback";
import { browserRuntime, saveBrowserSettings, validBrowserSource } from "../../../store/browser";
import type { ActionResult, BrowserIssue, BrowserRuntimeView, BrowserSource } from "../../../store/types";
import { pressedSlot } from "../../../ui/failure";
import { Button } from "../../../ui/Button";
import { Dialog, DialogField, DialogNotice } from "../../../ui/Dialog";
import { ChoiceItem, Menu, MenuTrigger } from "../../../ui/Menu";
import { SettingRow } from "../../../ui/Setting";
import { TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { scopedSettings, settingsTarget } from "../../environments/target";
import { baseName } from "../../thread/paths";
import { SelectRow, settingText } from "../rows";

export const sourceEntry = settingText("browser.source", { keywords: ["CDP", "Chromium", "Chrome", "Edge"] });

const labels: Record<BrowserSource, () => string> = {
  automatic: () => t("browser.automatic"),
  managed: () => t("browser.managed"),
  executable: () => t("browser.executable"),
  connected: () => t("browser.connected"),
  disabled: () => t("browser.disabled"),
};

const problems: Record<BrowserIssue, () => string> = {
  notInstalled: () => t("browser.notInstalled"),
  invalidPath: () => t("browser.invalidPath"),
  missingLibraries: () => t("browser.missingLibraries"),
  connectionFailed: () => t("browser.connectionFailed"),
  disabled: () => t("browser.disabledHint"),
  launchFailed: () => t("browser.launchFailed"),
};

type CustomSource = "executable" | "connected";
const current = () => scopedSettings().browser;

function SourceDialog(props: { kind: CustomSource; env: string; disabled: boolean; candidates: string[]; close: () => void }) {
  const { kind, env } = props;
  const connected = kind === "connected";
  const value = signal(connected ? current().endpoint : current().executable);
  const error = signal("");
  const tested = signal("");
  const available = () => !!value().trim() && settingsTarget() === env && !props.disabled;
  const valid = computed(() => available() && validBrowserSource(kind, value()));
  const edit = (next: string) => { value.set(next); error.set(""); tested.set(""); };
  const test = task(async () => {
    if (!available() || submit.busy()) return;
    if (!valid()) {
      error.set(t("browser.endpointHint"));
      return;
    }
    const endpoint = value().trim();
    const result = await browserRuntime(env, { action: "test", endpoint });
    if (endpoint !== value().trim()) return;
    if (result.error) error.set(result.error === "invalidParams" ? t("browser.endpointHint") : t("browser.connectionFailed"));
    else { tested.set(endpoint); error.set(""); }
  });
  const submit = task(async () => {
    if (!valid() || test.busy()) return;
    const result = await saveBrowserSettings(env, { kind: "source", source: kind, value: value().trim() });
    if (result.ok) props.close();
    else if (result.code === "invalidParams") error.set(connected ? t("browser.endpointHint") : t("browser.invalidPath"));
    else error.set(failureText(result.code));
  });
  const title = () => connected ? t("browser.endpoint") : t("browser.path");
  return (
    <Dialog open title={labels[kind]()} size="small" testID="browser-source-dialog" dismissLabel={t("common.cancel")}
      onOpenChange={(open) => { if (!open) props.close(); }} onSubmit={() => void submit()} busy={submit.busy()}
      actions={<>
        <If when={connected}>
          <Button size="small" label={t("browser.test")} disabled={!available() || submit.busy()} busy={test.busy()} testID="browser-test" onPress={() => void test()} />
        </If>
        <Button label={t("browser.saved")} variant="solid" disabled={!valid() || test.busy()} busy={submit.busy()}
          testID="browser-source-save" onPress={() => void submit()} />
      </>}>
      <If when={connected}><DialogNotice tone="neutral" testID="browser-connection-risk" title={t("browser.risk")} /></If>
      <DialogField label={title()} hint={connected ? t("browser.endpointHint") : t("browser.pathHint")}>
        <TextField label={title()} testID="browser-source-input" width="full" value={value()} autoFocus
          placeholder={connected ? "http://127.0.0.1:9222" : title()} disabled={submit.busy()} onEdit={edit} />
      </DialogField>
      <If when={!connected && props.candidates.length > 0}>
        <Menu label={t("browser.detected")} wide
          trigger={<MenuTrigger variant="picker" label={t("browser.detected")} testID="browser-detected" />}>
          <Each of={props.candidates} key={(path) => path}>
            {(path) => <ChoiceItem label={path()} onSelect={() => edit(path())} />}
          </Each>
        </Menu>
      </If>
      <If when={error()}>{(message) => <DialogNotice tone="error" title={message()} testID="browser-editor-error" />}</If>
      <If when={tested()}><Txt tone="success" size="small">{t("browser.connectedOk")}</Txt></If>
    </Dialog>
  );
}

function Engine(props: { disabled: boolean; env: string }) {
  const { env } = props;
  const custom = signal<CustomSource>();
  const status = resource(computed(() => !props.disabled && JSON.stringify([current().source, current().endpoint, current().executable])),
    () => browserRuntime(env, { action: "status" }));
  const manage = task(async (action: "install" | "remove") => {
    const slot = pressedSlot();
    const run = async (): Promise<ActionResult> => {
      if (env !== settingsTarget() || props.disabled || current().source !== "managed") return { ok: true };
      const result = await browserRuntime(env, { action });
      if (result.error) return { ok: false, code: result.error };
      status.refetch();
      return { ok: true };
    };
    if (action === "install") return report(await run(), failureText, slot);
    await confirmAndRun({
      title: t("browser.removeEngine"), body: t("browser.removeEngineHint"), action: t("browser.removeEngine"),
      target: { icon: "web", name: labels.managed() }, destructive: true,
    }, run);
  });
  const hint = (state?: BrowserRuntimeView) => {
    if (state?.error) return failureText(state.error);
    if (state?.issue && current().source !== "managed") return problems[state.issue]();
    const descriptions: Record<BrowserSource, () => string> = {
      automatic: () => state?.candidates[0] ? baseName(state.candidates[0]) : t("browser.automaticHint"),
      managed: () => {
        if (state?.previousVersion) return t("browser.previous", { version: state.previousVersion, next: state.version });
        if (!state) return t("settings.status.checking");
        return state.installed ? t("browser.installed", { version: state.version }) : t("browser.downloadHint");
      },
      disabled: problems.disabled,
      connected: () => t("browser.risk"),
      executable: () => baseName(current().executable),
    };
    return descriptions[current().source]();
  };
  const installLabel = () => status()?.installed ? t("browser.removeEngine") : t("browser.download");
  const source = () => current().source;
  const edit = () => {
    const next = source();
    if (next === "executable" || next === "connected") custom.set(next);
  };
  return (
    <>
      <SelectRow entry={sourceEntry} testID="setting-browser-source" disabled={props.disabled || manage.busy()}
        value={source()} description={hint(status())}
        options={(Object.keys(labels) as BrowserSource[]).filter((value) => value !== "disabled").map((value) => ({ value, label: labels[value]() }))}
        save={async (source) => {
          if (source === "executable" || source === "connected") {
            custom.set(source);
            return;
          }
          return saveBrowserSettings(env, { kind: "source", source });
        }} />
      <If when={source() === "managed"}>
        <SettingRow title={t("browser.runtime")} description={status() ? status()?.location ?? t("browser.downloadHint") : t("settings.status.checking")} detail={
          <If when={status()?.missing.length ? status() : null}>
            {(state) => <View class="items-start gap-1">
              <Txt tone="warning" size="small">{t("browser.missingLibraries")} {state().missing.join(", ")}</Txt>
              <CopyButton label={t("browser.copyInstall")} size="small" testID="browser-library-command"
                text={() => "sudo apt-get install libnss3 libnspr4 libatk1.0-0 libatk-bridge2.0-0 libcups2 libdrm2 libxkbcommon0 libxcomposite1 libxdamage1 libxfixes3 libxrandr2 libgbm1 libasound2"} />
            </View>}
          </If>
        }>
          <If when={!!status()?.previousVersion}>
            <Button label={t("browser.removeEngine")} disabled={props.disabled} busy={status.loading() || manage.busy()}
              size="small" testID="browser-runtime-remove-old" onPress={() => void manage("remove")} />
          </If>
          <Button testID="browser-runtime-action" disabled={props.disabled || (!!status() && !status()?.location)} busy={manage.busy() || status.loading()}
            label={status()?.previousVersion ? t("browser.update") : installLabel()} labels={[t("browser.update"), t("browser.removeEngine"), t("browser.download")]} size="small" variant="outline"
            onPress={() => void manage(status()?.installed ? "remove" : "install")} />
        </SettingRow>
      </If>
      <If when={source() === "executable" || source() === "connected"}>
        <SettingRow title={source() === "connected" ? t("browser.endpoint") : t("browser.path")}
          description={source() === "connected" ? current().endpoint : current().executable}>
          <Button label={t("browser.configure")} testID="browser-source-edit" size="small" variant="outline" disabled={props.disabled} onPress={edit} />
        </SettingRow>
      </If>
      <If when={custom()}>{(kind) => <SourceDialog kind={kind()} env={env} disabled={props.disabled} candidates={status()?.candidates ?? []} close={() => custom.set(undefined)} />}</If>
    </>
  );
}

export function AgentBrowserSource(props: { disabled: boolean }) {
  return <Each of={current().source === "disabled" ? [] : [settingsTarget()]} key={(env) => env}>
    {(env) => <Engine env={env()} disabled={props.disabled} />}
  </Each>;
}
