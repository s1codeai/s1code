import { View, type ViewRef } from "nsh";
import { pending } from "../../lib/timers";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { shortPath } from "../../shared/names";
import { Button } from "../../ui/Button";
import { Checkbox } from "../../ui/Checkbox";
import { IconButton } from "../../ui/IconButton";
import { SettingCard } from "../../ui/Setting";
import { errorStatus, StatusLine } from "../../ui/Status";
import { settingCell } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { VirtualRows } from "../../ui/VirtualRows";
import { SkeletonRows } from "../../ui/Skeleton";
import type { ProjectImports } from "./imports";

export function ImportList(props: { history: ProjectImports; busy: boolean }) {
  const history = props.history;
  let summary: ViewRef | undefined;
  const reveal = pending();
  const scan = async () => {
    await history.find();
    reveal.frame(() => summary?.reveal({ vertical: "center", animated: false }));
  };
  const locked = () => props.busy || history.find.busy() || !history.writable();
  const issue = () => !history.writable() ? t("welcome.noAccess") : history.scanError();
  const every = () => history.selected().size === history.available().length;
  return (
    <View class="gap-2" testID="import-projects">
      <View class="flex-row items-center gap-3">
        <View class="min-w-0 flex-1 gap-0.5">
          <Txt weight="medium">{t("welcome.projects")}</Txt>
          <StatusLine status={errorStatus(issue(), { testID: "import-projects-error" })}
            hint={history.scan() ? t("welcome.historyHint") : t("welcome.projects.prompt")} multiline />
        </View>
        <If when={history.scan()} else={
          <Button variant="outline" label={t("welcome.projects.find")} busy={history.find.busy()} disabled={locked()}
            onPress={() => void scan()} testID="import-projects-find" />
        }>
          <IconButton icon="refresh" label={t("welcome.scanAgain")} tip busy={history.find.busy()}
            disabled={locked()} onPress={() => void scan()} testID="import-rescan" />
        </If>
      </View>
      <If when={history.find.busy() && !history.scan()}>
        <SettingCard><SkeletonRows look="setting" count={4} label={t("welcome.projects.find")} testID="import-projects-loading" /></SettingCard>
      </If>
      <If when={history.scan()}>
        {(scan) => <>
          <If when={scan().candidates.length > 0} else={<Txt tone="3" testID="import-projects-none">{t("welcome.projects.none")}</Txt>}>
            <View ref={(view) => { summary = view; }} class="flex-row items-center justify-between gap-2">
              <Txt size="small" tone="3" tabular>{t("welcome.selected", { selected: history.selected().size, total: history.available().length })}</Txt>
              <Button size="small" label={every() ? t("welcome.clear") : t("welcome.all")} labels={[t("welcome.clear"), t("welcome.all")]} disabled={locked() || !history.available().length}
                onPress={() => void history.choose(new Set(every() ? [] : history.available()))} testID="import-all" />
            </View>
            <SettingCard>
              <VirtualRows each={scan().candidates} keyExtractor={candidate => candidate.path} estimatedItemSize={54}>
                {(candidate) => {
                  const path = () => candidate().path;
                  const done = () => history.completed().has(path());
                  return (
                    <View testID={`import-project-${path()}`} class={`py-2 ${settingCell}`}>
                      <Checkbox label={candidate().title} checked={history.selected().has(path())} disabled={locked() || done()}
                        onChange={(on) => history.toggle(path(), on)}>
                        <View class="min-w-0 flex-1">
                          <View class="flex-row items-center gap-2">
                            <Txt lines={1} shrink>{candidate().title}</Txt>
                            <If when={history.alreadyAdded(candidate()) && !done()}><Txt size="small" tone="3">{t("welcome.existing")}</Txt></If>
                          </View>
                          <Txt size="code" tone="3" lines={1} middle>{shortPath(path())}</Txt>
                          <StatusLine status={errorStatus(history.failed().get(path()))} multiline />
                        </View>
                        <Txt size="small" tone={done() ? "success" : "3"}>{done() ? t("welcome.imported") : tn("welcome.projects.threads", candidate().threadCount)}</Txt>
                      </Checkbox>
                    </View>
                  );
                }}
              </VirtualRows>
            </SettingCard>
          </If>
          <If when={scan().truncated}><Txt size="small" tone="warning">{t("welcome.projects.truncated")}</Txt></If>
        </>}
      </If>
      <If when={history.saveError()}><Txt size="small" tone="warning">{t("welcome.choicesFailed")}</Txt></If>
    </View>
  );
}
