import { keymap } from "nsh";
import { t } from "nsh/i18n";
import { searchOpen } from "../../shared/dialogs";
import { persist } from "../../shared/feedback";
import { shortcuts } from "../../shared/shortcuts";
import { settingsIn } from "../../store/session";
import { saveDiffSettings } from "../../store/settings";
import type { DiffLayout } from "../../store/types";
import { Kbd } from "../../ui/Kbd";
import { Menu, MenuIconTrigger, MenuItem, MenuNote, MenuSeparator } from "../../ui/Menu";
import { ignoreWhitespace, tree, whitespaceOverride, wrapLines, wrapOverride } from "./diff";

export type DiffCommand = {
  id: string;
  label: () => string;
  run: () => void;
  shortcut?: string;
  menuLabel?: () => string;
  disabled?: () => boolean;
  selected?: () => boolean;
};

export const widePane = 720;

const layoutModes: DiffLayout[] = ["stacked", "split"];
const layoutLabels: Record<DiffLayout, () => string> = {
  stacked: () => t("diff.stacked"),
  split: () => t("diff.split"),
};
const layoutKeys: Record<DiffLayout, string> = {
  stacked: shortcuts.diffStacked,
  split: shortcuts.diffSplit,
};

export function diffLayout(envId: () => string, narrow: () => boolean, offline: () => boolean) {
  const saved = () => settingsIn(envId()).diff.layout;
  const mode = (): DiffLayout => narrow() ? "stacked" : saved();
  const commands = layoutModes.map((value): DiffCommand => ({
    id: `diff-layout-${value}`,
    label: layoutLabels[value],
    menuLabel: () => value === "split" && narrow() ? t("diff.splitNeedsWidth") : layoutLabels[value](),
    shortcut: layoutKeys[value],
    selected: () => mode() === value,
    disabled: () => offline() || (value === "split" && narrow()),
    run: () => { if (saved() !== value) persist(saveDiffSettings(envId(), { layout: value })); },
  }));
  return { mode, commands };
}

export function diffOptions(source: {
  envId: () => string;
  empty: () => boolean;
  allClosed: () => boolean;
  closeAll: (closed: boolean) => void;
  whitespaceLocked?: () => boolean;
}): { items: DiffCommand[]; tree: DiffCommand } {
  const wrap = () => wrapLines(source.envId());
  const whitespace = () => ignoreWhitespace(source.envId());
  const locked = () => source.whitespaceLocked?.() === true;
  const treeCommand: DiffCommand = {
    id: "diff-tree-toggle",
    label: () => tree().tree ? t("diff.hideTree") : t("diff.showTree"),
    menuLabel: () => t("diff.fileTree"),
    shortcut: shortcuts.diffTree,
    selected: () => tree().tree,
    disabled: source.empty,
    run: () => tree.set({ tree: !tree().tree }),
  };
  return {
    tree: treeCommand,
    items: [
      { id: "diff-wrap", label: () => t("diff.wrap"), shortcut: shortcuts.diffWrap, selected: wrap,
        run: () => wrapOverride.set(!wrap()) },
      { id: "diff-whitespace", label: () => t("diff.ignoreWhitespace"), shortcut: shortcuts.diffWhitespace,
        selected: () => !locked() && whitespace(), disabled: locked, run: () => whitespaceOverride.set(!whitespace()) },
      { id: "diff-collapse-all", label: () => source.allClosed() ? t("diff.expandAll") : t("diff.collapseAll"),
        shortcut: shortcuts.diffCollapse, disabled: source.empty, run: () => source.closeAll(!source.allClosed()) },
      treeCommand,
    ],
  };
}

export function bindDiffCommands(commands: Pick<DiffCommand, "shortcut" | "disabled" | "run">[], active: () => boolean = () => true) {
  keymap.bind(Object.fromEntries(commands.flatMap((command) => command.shortcut ? [[
    command.shortcut, () => { if (active() && !searchOpen() && !command.disabled?.()) command.run(); },
  ]] : [])), { when: "notEditing" });
}

function DiffMenuItems(props: { items: DiffCommand[] }) {
  return (
    <Each of={props.items} key={(item) => item.id}>
      {(item) => <MenuItem label={item().menuLabel?.() ?? item().label()} checkable={item().selected !== undefined} checked={item().selected?.()}
        disabled={item().disabled?.()} trailing={<If when={item().shortcut}>{(keys) => <Kbd keys={keys()} />}</If>} checkSlot closeOnSelect={item().selected === undefined}
        onSelect={item().run} testID={item().id} />}
    </Each>
  );
}

export function DiffOptionsMenu(props: { layout: DiffCommand[]; items: DiffCommand[] }) {
  return (
    <Menu label={t("diff.options")} align="end" trigger={<MenuIconTrigger icon="settings" size={24} iconSize={14}
      label={t("diff.options")} testID="diff-options-trigger" />}>
      <MenuNote text={t("diff.layout")} />
      <DiffMenuItems items={props.layout} />
      <MenuSeparator />
      <DiffMenuItems items={props.items} />
    </Menu>
  );
}
