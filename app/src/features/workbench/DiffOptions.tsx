import { computed, keymap, signal } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { searchOpen } from "../../shared/dialogs";
import { diffPrefs, setDiffPrefs } from "../../shared/diffPrefs";
import { persist } from "../../shared/feedback";
import { shortcuts } from "../../shared/shortcuts";
import type { DiffLayout } from "../../store/types";
import { Kbd } from "../../ui/Kbd";
import { Menu, MenuIconTrigger, MenuItem, MenuNote, MenuSeparator } from "../../ui/Menu";
import { tree } from "./diff";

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

export type DiffTree = { mounted: boolean; shown: boolean; overlay: boolean; toggle: () => void };

const layoutModes: DiffLayout[] = ["stacked", "split"];
const layoutLabels: Record<DiffLayout, () => string> = {
  stacked: () => t("diff.stacked"),
  split: () => t("diff.split"),
};
const layoutKeys: Record<DiffLayout, string> = {
  stacked: shortcuts.diffStacked,
  split: shortcuts.diffSplit,
};

export function diffLayout(narrow: () => boolean, offline: () => boolean) {
  const saved = () => diffPrefs().layout;
  const mode = (): DiffLayout => narrow() ? "stacked" : saved();
  const commands = layoutModes.map((value): DiffCommand => ({
    id: `diff-layout-${value}`,
    label: layoutLabels[value],
    menuLabel: () => value === "split" && narrow() ? t("diff.splitNeedsWidth") : layoutLabels[value](),
    shortcut: layoutKeys[value],
    selected: () => mode() === value,
    disabled: () => offline() || (value === "split" && narrow()),
    run: () => { if (saved() !== value) persist(setDiffPrefs({ layout: value })); },
  }));
  return { mode, commands };
}

function diffTree(narrow: () => boolean, empty: () => boolean): () => DiffTree {
  const overCode = signal(false);
  watch(narrow, () => overCode.set(false));
  const toggle = () => {
    if (!narrow()) return tree.set({ tree: !tree().tree });
    if (!overCode()) tree.set({ tree: true });
    overCode.set(!overCode());
  };
  const open = () => tree().tree && !empty();
  const shown = () => open() && (!narrow() || overCode());
  const mounted = computed<boolean>((last: boolean | undefined) => open() && (shown() || last === true));
  return () => ({ mounted: mounted(), shown: shown(), overlay: narrow(), toggle });
}

export function diffOptions(source: {
  narrow: () => boolean;
  empty: () => boolean;
  allClosed: () => boolean;
  closeAll: (closed: boolean) => void;
  whitespaceLocked?: () => boolean;
}): { items: DiffCommand[]; tree: DiffCommand; panel: () => DiffTree } {
  const panel = diffTree(source.narrow, source.empty);
  const wrap = () => diffPrefs().wrapLines;
  const whitespace = () => diffPrefs().ignoreWhitespace;
  const locked = () => source.whitespaceLocked?.() === true;
  const treeCommand: DiffCommand = {
    id: "diff-tree-toggle",
    label: () => panel().shown ? t("diff.hideTree") : t("diff.showTree"),
    menuLabel: () => t("diff.fileTree"),
    shortcut: shortcuts.diffTree,
    selected: () => panel().shown,
    disabled: source.empty,
    run: () => panel().toggle(),
  };
  return {
    tree: treeCommand,
    panel,
    items: [
      { id: "diff-wrap", label: () => t("diff.wrap"), shortcut: shortcuts.diffWrap, selected: wrap,
        run: () => persist(setDiffPrefs({ wrapLines: !wrap() })) },
      { id: "diff-whitespace", label: () => t("diff.ignoreWhitespace"), shortcut: shortcuts.diffWhitespace,
        selected: () => !locked() && whitespace(), disabled: locked, run: () => persist(setDiffPrefs({ ignoreWhitespace: !whitespace() })) },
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
    <Menu label={t("diff.options")} align="end" trigger={<MenuIconTrigger icon="settings" size="small"
      label={t("diff.options")} testID="diff-options-trigger" />}>
      <MenuNote text={t("diff.layout")} />
      <DiffMenuItems items={props.layout} />
      <MenuSeparator />
      <DiffMenuItems items={props.items} />
    </Menu>
  );
}
