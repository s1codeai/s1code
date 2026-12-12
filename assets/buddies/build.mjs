import { build } from "esbuild";
import fs from "node:fs";

const js = await build({
  entryPoints: ["src/main.tsx"],
  bundle: true,
  outdir: "out",
  minify: true,
  jsx: "automatic",
  format: "iife",
  write: false,
  define: { "process.env.NODE_ENV": '"production"' },
  legalComments: "external",
  target: ["es2022"],
});
const style =
  fs.readFileSync("src/gallery.css", "utf8") + js.outputFiles.find((f) => f.path.endsWith(".css")).text;
const notices = [
  fs.readFileSync("NOTICE.txt", "utf8"),
  ...js.outputFiles.filter((f) => f.path.endsWith(".LEGAL.txt")).map((f) => f.text),
]
  .join("\n")
  .replaceAll("&", "&amp;")
  .replaceAll("<", "&lt;");
const page =
  '<!doctype html><html lang="zh-CN"><head><meta charset="utf-8"><title>s1code · 毛绒伙伴</title><meta name="viewport" content="width=device-width,initial-scale=1"><style>' +
  style +
  '</style></head><body><div id="root"></div><script>' +
  js.outputFiles.find((f) => f.path.endsWith(".js")).text.replaceAll("</script", "<\\/script") +
  "</script>\n<pre hidden>" +
  notices +
  "</pre></body></html>\n";
fs.writeFileSync("studio.html", page);
