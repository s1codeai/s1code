import { batch, keymap, Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { logShownFailure } from "../../lib/problems";
import { task } from "../../lib/reactive";
import { environmentName } from "../../shared/names";
import { noticeImported } from "../../shared/notices";
import { shortcuts } from "../../shared/shortcuts";
import { waitForImportedProject } from "../../store/onboarding";
import { startNewThread } from "../../store/selection";
import { environmentOf } from "../../store/session";
import { Button } from "../../ui/Button";
import { isNarrow } from "../../ui/layout";
import { scrollbarTheme } from "../../ui/scrollbar";
import { errorStatus, StatusLine } from "../../ui/Status";
import { TitleBar } from "../../ui/TitleBar";
import { NoticeHost } from "../../ui/TopNotice";
import { Txt } from "../../ui/Txt";
import { ImportList } from "./ImportList";
import { projectImports } from "./imports";
import { importing, leaveImport, type ImportVisit } from "./importVisit";

export function ImportPage(props: { visit: ImportVisit }) {
  const visit = props.visit;
  const { envId } = visit;
  const history = projectImports(envId);
  const opening = signal(false);
  const failure = signal<string | null>(null);
  const canImport = () => history.writable() && history.selected().size > 0;
  const back = () => {
    if (!importing()) leaveImport(visit, true);
  };
  keymap.bind(shortcuts.close, back, { when: "notEditing" });
  const finish = task(async (skip = false) => {
    importing.set(true);
    failure.set(null);
    try {
      if (!skip && canImport() && !await history.run()) return;
      if (!skip && history.scan() && history.writable()) await history.clear();
      const projectId = history.landing();
      opening.set(!!projectId);
      const arrived = projectId && await waitForImportedProject(envId, projectId);
      batch(() => {
        leaveImport(visit, !arrived);
        if (projectId && arrived) startNewThread({ envId, projectId });
      });
      noticeImported(history.imported());
    } catch (error) {
      logShownFailure("Could not finish the import", error);
      failure.set(t("welcome.finishFailed"));
    } finally {
      opening.set(false);
      importing.set(false);
    }
  });
  const issue = () => {
    if (failure()) return failure();
    const errors = history.failed();
    if (errors.size === 1) return [...errors.values()][0];
    return errors.size > 0 ? tn("welcome.unfinished", errors.size) : null;
  };
  const label = () => {
    if (opening()) return t("welcome.opening");
    if (finish.busy()) return t("welcome.importing");
    if (!canImport()) return t("common.close");
    return history.failed().size > 0 ? t("welcome.retryImport") : tn("welcome.importProjects", history.selected().size);
  };
  return (
    <View testID="import-page" class="h-full min-w-0 flex-1 flex-col bg-background">
      <NoticeHost />
      <TitleBar left right>
        <Button icon="arrow-left" label={t("settings.page.projects")} disabled={finish.busy()} onPress={back} testID="import-back" />
      </TitleBar>
      <Scroll scrollbar={scrollbarTheme} smoothWheel class="min-h-0 flex-1" contentClass="items-center pb-6">
        <View class="w-full max-w-160 gap-6" classList={{ "px-4 pt-3": isNarrow(), "px-6 pt-6": !isNarrow() }}>
          <View class="gap-1">
            <Txt size="hero" weight="medium">{t("welcome.history")}</Txt>
            <Txt tone="3">{environmentName(environmentOf(envId), envId)}</Txt>
          </View>
          <ImportList history={history} busy={finish.busy()} />
        </View>
      </Scroll>
      <View class="w-full shrink-0 items-center border-t border-line-1">
        <View class="w-full max-w-160 gap-2 py-3" classList={{ "px-4": isNarrow(), "px-6": !isNarrow() }}>
          <If when={issue() || history.progress()}>
            <StatusLine status={errorStatus(issue(), { testID: "import-error" })} hint={history.progress()} multiline />
          </If>
          <View class="flex-row flex-wrap items-center justify-end gap-2">
            <If when={history.failed().size > 0}>
              <Button label={t("welcome.later")} disabled={finish.busy()} testID="import-later" onPress={() => void finish(true)} />
            </If>
            <Button variant="solid" label={label()} labels={[t("welcome.opening"), t("welcome.importing"), t("common.close"), t("welcome.retryImport"), tn("welcome.importProjects", history.available().length)]} busy={finish.busy()} disabled={finish.busy() || history.find.busy()}
              onPress={() => void finish()} testID="import-start" />
          </View>
        </View>
      </View>
    </View>
  );
}
