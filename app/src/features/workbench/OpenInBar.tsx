import { computed, View } from "nsh";
import { t } from "nsh/i18n";
import { copyText } from "../../shared/feedback";
import { detailsRowVisible } from "../../shared/layout";
import { isOnline, threadKey } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { control, corner } from "../../ui/control";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { ChoiceItem, Menu, MenuSeparator } from "../../ui/Menu";
import { SkeletonBar, SkeletonIcon } from "../../ui/Skeleton";
import { focusRing, rowHover } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { editorChoicesFor, editorLabel, editorShortLabel, hasFileManager, openInEditor, preferredEditorFor } from "./editors";
import { availableCheckout } from "./git";
import { branchOf, offersEditor, opensInEditor } from "./OpenInSummary";

type Primary = { icon: IconName; label: string; name?: string; run: () => void; opens?: string; blocked?: boolean };

function OpenInItems(props: { thread: ThreadView }) {
  const editors = () => opensInEditor(props.thread) ? editorChoicesFor(props.thread) : [];
  const preferred = () => preferredEditorFor(props.thread)?.kind;
  const branch = () => detailsRowVisible("branch") && props.thread.gitStatus?.branch ? branchOf(props.thread) : undefined;
  return (
    <>
      <Each of={editors()} key={(editor) => editor.kind}>
        {(editor) => (
          <ChoiceItem label={t("details.openIn", { editor: editorLabel(editor().kind) })} checked={editor().kind === preferred()}
            testID={`tools-open-${editor().kind}`} onSelect={() => openInEditor(props.thread, editor().kind, undefined, true)} />
        )}
      </Each>
      <If when={hasFileManager(props.thread)}>
        <ChoiceItem label={editorLabel("finder")} testID="tools-open-finder" onSelect={() => openInEditor(props.thread, "finder")} />
      </If>
      <MenuSeparator />
      <If when={availableCheckout(props.thread)}>
        {(path) => <ChoiceItem label={t("workspace.copyPath")} testID="tools-copy-path" onSelect={() => copyText(path(), "path")} />}
      </If>
      <If when={branch()}>
        {(name) => <ChoiceItem label={t("details.copyBranch")} testID="tools-copy-branch" onSelect={() => copyText(name(), "branch")} />}
      </If>
    </>
  );
}

export function OpenInBar(props: { thread: ThreadView }) {
  const checkout = () => detailsRowVisible("editor") ? availableCheckout(props.thread) : undefined;
  const waiting = () => checkout() !== undefined && !opensInEditor(props.thread) && offersEditor(props.thread);
  const place = () => JSON.stringify([threadKey(props.thread), checkout()]);
  const current = (): Primary | undefined => {
    const path = checkout();
    if (!path || waiting()) return undefined;
    const editor = opensInEditor(props.thread) ? preferredEditorFor(props.thread)?.kind : undefined;
    if (editor) return { icon: "code", label: t("details.openIn", { editor: editorShortLabel(editor) }), name: t("details.openIn", { editor: editorLabel(editor) }), run: () => openInEditor(props.thread, editor, undefined, true), opens: place() };
    if (hasFileManager(props.thread)) return { icon: "folder", label: t("tools.openFolder"), name: t("details.openIn", { editor: editorLabel("finder") }), run: () => openInEditor(props.thread, "finder"), opens: place() };
    return { icon: "copy", label: t("workspace.copyPath"), run: () => copyText(path, "path") };
  };
  const primary = computed<Primary | undefined>((held) => {
    const next = current();
    if (next?.opens || isOnline(props.thread.envId) || !held?.opens || held.opens !== place()) return next;
    return { ...held, blocked: true };
  });
  return (
    <If when={primary()} else={
      <If when={waiting()}><View class="h-7 flex-row items-center gap-2 pl-2"><SkeletonIcon /><SkeletonBar class="h-2 w-24" fill="soft" /></View></If>
    }>
      {(action) => (
        <View class={`group h-7 w-full flex-row items-center ${corner.row} ${rowHover}`} testID="tools-open-in">
          <View role="button" testID="tools-open-editor" accessibilityLabel={action().name ?? action().label} accessibilityState={{ disabled: action().blocked === true }}
            onPress={() => { if (!action().blocked) action().run(); }} classList={{ "opacity-40": action().blocked === true }}
            class={`min-w-0 flex-1 flex-row items-center gap-2 pl-2 ${control[28].height} ${corner.rowStart} ${focusRing}`}>
            <Icon name={action().icon} size={16} tone="3" />
            <Txt grow lines={1} tone="2" hoverTone="1">{action().label}</Txt>
          </View>
          <Menu label={t("tools.moreLocations")} align="end" trigger={
            <View testID="tools-open-menu" accessibilityLabel={t("tools.moreLocations")}
              class={`shrink-0 items-center justify-center ${control[28].square} ${corner.rowEnd} ${focusRing}`}>
              <Icon name="chevron-down" size={16} tone="4" hoverTone="1" />
            </View>
          }>
            <OpenInItems thread={props.thread} />
          </Menu>
        </View>
      )}
    </If>
  );
}
