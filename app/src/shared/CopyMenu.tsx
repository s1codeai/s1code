import { untracked, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { copiesPictures } from "../lib/pictures";
import { ChoiceItem, MenuItem, SubMenu } from "../ui/Menu";
import { copyFrom, copyImage, copyText, type Readable } from "./feedback";
import type { CopiedThing } from "./notices";

type CopyWhat = Extract<CopiedThing, "branch" | "command" | "contents" | "hash" | "image" | "link" | "number" | "path" | "relativePath" | "title">;

export type CopyEntry = { trailing?: JSX.Element } & (
  | { what: "image"; read: () => Promise<string> }
  | { what: Exclude<CopyWhat, "image">; text: () => string }
  | { what: "contents" | "path"; load: () => Promise<Readable> }
);

const names: Record<CopyWhat, () => string> = {
  branch: () => t("menu.branch"),
  command: () => t("menu.checkout"),
  contents: () => t("menu.contents"),
  hash: () => t("menu.hash"),
  image: () => t("menu.image"),
  link: () => t("menu.link"),
  number: () => t("menu.number"),
  path: () => t("menu.path"),
  relativePath: () => t("menu.relativePath"),
  title: () => t("menu.title"),
};

const alone: Partial<Record<CopyWhat, () => string>> = {
  contents: () => t("files.copyContents"),
  image: () => t("menu.copyImage"),
  path: () => t("files.copyPath"),
  relativePath: () => t("files.copyRelativePath"),
};

function copyEntry(entry: CopyEntry) {
  if ("read" in entry) copyImage(entry.read);
  else if ("load" in entry) copyFrom(entry.load, entry.what);
  else copyText(entry.text(), entry.what);
}

export function CopyMenu(props: { entries: CopyEntry[] }) {
  const entries = untracked(() => props.entries.filter((entry) => copiesPictures || !("read" in entry)));
  const [first, ...rest] = entries;
  const label = first && !rest.length ? alone[first.what] : undefined;
  return (
    <If when={first}>
      {(only) => (
        <If when={label} else={
          <SubMenu icon="copy" label={t("thread.copy")} testID="menu-copy">
            <Each of={entries} key={(entry) => entry.what}>
              {(entry) => <ChoiceItem label={names[entry().what]()} trailing={entry().trailing} testID={`menu-copy-${entry().what}`} onSelect={() => copyEntry(entry())} />}
            </Each>
          </SubMenu>
        }>
          {(whole) => <MenuItem icon="copy" label={whole()()} testID={`menu-copy-${only().what}`} onSelect={() => copyEntry(only())} />}
        </If>
      )}
    </If>
  );
}
