import { readFile } from "node:fs/promises";

for (const fixture of process.argv.slice(2)) {
  const source = await readFile(fixture, "utf8");
  const lines = source.trimEnd().split(/\r?\n/);
  const accepted = lines.filter((line) => line.includes("=")).length;
  console.log(JSON.stringify({ fixture, physicalLines: lines.length, accepted }));
}
