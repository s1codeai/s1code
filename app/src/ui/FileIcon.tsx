import { colorScheme, Image } from "nsh";
import data from "../../assets/file-icons/catppuccin.json";
import { classes, iconSize } from "./styles";

type Scheme = "light" | "dark";

type Catalog = {
  palettes: Record<Scheme, Record<string, string>>;
  icons: Record<string, string>;
  extensions: Record<string, string>;
  fileNames: Record<string, string>;
};

const catalog = data as unknown as Catalog;
const fallback = "_file";
const sources = new Map<string, string>();

export function fileIconName(path: string): string {
  const name = path.slice(path.lastIndexOf("/") + 1).toLowerCase();
  const named = catalog.fileNames[name];
  if (named) return named;
  for (let dot = name.indexOf("."); dot >= 0; dot = name.indexOf(".", dot + 1)) {
    const icon = catalog.extensions[name.slice(dot + 1)];
    if (icon) return icon;
  }
  return fallback;
}

function source(icon: string, scheme: Scheme): string {
  const key = `${scheme}:${icon}`;
  const cached = sources.get(key);
  if (cached) return cached;
  const palette = catalog.palettes[scheme];
  const markup = (catalog.icons[icon] ?? catalog.icons[fallback] ?? "").replace(/\{([a-z0-9]+)\}/g, (token, name: string) => palette[name] ?? token);
  const uri = `data:image/svg+xml;utf8,${encodeURIComponent(markup)}`;
  sources.set(key, uri);
  return uri;
}

const fileSize = { ...iconSize, 24: "size-6", 48: "size-12" };

export function FileIcon(props: ({ path: string; glyph?: never } | { glyph: "csv" | "drawio"; path?: never }) & {
  size?: 14 | 16 | 24 | 32 | 48;
  testID?: string;
}) {
  return (
    <Image
      testID={props.testID}
      src={source(props.glyph ?? fileIconName(props.path), colorScheme())}
      accessibilityElementsHidden
      class={classes("shrink-0", fileSize[props.size ?? 16], props.glyph === "drawio" && "tint-diagram")}
    />
  );
}
