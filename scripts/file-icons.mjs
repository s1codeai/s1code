import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { execFileSync } from "node:child_process";

const source = process.argv[2];
if (!source) {
  console.error("usage: node scripts/file-icons.mjs <catppuccin/vscode-icons checkout>");
  process.exit(2);
}
const root = new URL("..", import.meta.url).pathname;
const out = join(root, "app/assets/file-icons");

function mapping(file) {
  const text = readFileSync(join(source, "src/defaults", file), "utf8");
  const start = text.indexOf("= {") + 2;
  const body = text.slice(start, text.indexOf("\n}\n", start) + 2)
    .replace(/\/\/[^\n]*/g, "")
    .replace(/'([^']*)'/g, (_, value) => JSON.stringify(value))
    .replace(/([{,\s])([A-Za-z_][A-Za-z0-9_]*):/g, '$1"$2":')
    .replace(/,(\s*[}\]])/g, "$1");
  return JSON.parse(body);
}

const svg = (flavour, name) => readFileSync(join(source, "icons", flavour, `${name}.svg`), "utf8");
const compact = (markup) => markup.replace(/>\s+</g, "><").replace(/\s+/g, " ").trim();
const slots = (markup) => [...markup.matchAll(/var\(--vscode-ctp-([a-z0-9]+)\)|#[0-9a-fA-F]{6}\b|#[0-9a-fA-F]{3}\b/g)].map((match) => match[1] ?? match[0].toLowerCase());

const files = mapping("fileIcons.ts");
const names = ["_file", ...Object.keys(files)];
const palettes = { light: {}, dark: {} };
const shared = Object.fromEntries(names.map((name) => [name, svg("css-variables", name)]));
for (const name of names) {
  const tokens = slots(shared[name]);
  for (const [scheme, flavour] of [["light", "latte"], ["dark", "mocha"]]) {
    const colours = slots(svg(flavour, name));
    if (colours.length !== tokens.length) throw new Error(`${name}: ${flavour} colours do not line up`);
    tokens.forEach((token, index) => {
      if (token.startsWith("#")) return;
      const known = palettes[scheme][token];
      if (known && known !== colours[index]) throw new Error(`${token} is both ${known} and ${colours[index]}`);
      palettes[scheme][token] = colours[index];
    });
  }
}
const lightTokens = Object.fromEntries(Object.entries(palettes.light).map(([token, colour]) => [colour, token]));
const icons = Object.fromEntries(names.map((name) => [
  name,
  compact(shared[name])
    .replace(/var\(--vscode-ctp-([a-z0-9]+)\)/g, "{$1}")
    .replace(/#[0-9a-fA-F]{6}\b/g, (colour) => (lightTokens[colour.toLowerCase()] ? `{${lightTokens[colour.toLowerCase()]}}` : colour)),
]));

const extensions = {};
const fileNames = {};
for (const [name, entry] of Object.entries(files)) {
  for (const extension of entry.fileExtensions ?? []) extensions[extension.toLowerCase()] ??= name;
  for (const fileName of entry.fileNames ?? []) fileNames[fileName.toLowerCase()] ??= name;
}

const commit = execFileSync("git", ["-C", source, "rev-parse", "HEAD"], { encoding: "utf8" }).trim();
const { version } = JSON.parse(readFileSync(join(source, "package.json"), "utf8"));
mkdirSync(out, { recursive: true });
copyFileSync(join(source, "LICENSE"), join(out, "LICENSE"));
writeFileSync(
  join(out, "catppuccin.json"),
  `${JSON.stringify({ source: "catppuccin/vscode-icons", version, commit, palettes, icons, extensions, fileNames })}\n`,
);
console.log(`${Object.keys(icons).length} icons, ${Object.keys(extensions).length} extensions, ${Object.keys(fileNames).length} file names`);
