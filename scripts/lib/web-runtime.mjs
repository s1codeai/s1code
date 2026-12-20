import { execFileSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, renameSync, rmSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../..", import.meta.url));
const revision = process.env.CARGO_S1_WEB_PATCH;
if (!/^[0-9a-f]{40,64}$/.test(revision)) throw new Error("Missing Web runtime patch revision");
const cache = join(root, "app/target/nsh-web");
const destination = join(cache, revision);
const crates = ["nsh-core", "nsh-base"];

function prepare() {
  const index = process.argv.indexOf("--manifest-path");
  if (index < 0) throw new Error("Missing NSH Web workspace manifest");
  const { packages } = JSON.parse(execFileSync(process.env.CARGO, [
    "metadata", "--format-version", "1", "--locked", "--manifest-path", process.argv[index + 1],
    "--filter-platform", "wasm32-unknown-unknown",
  ], { encoding: "utf8", maxBuffer: 32 * 1024 * 1024 }));
  mkdirSync(cache, { recursive: true });
  const staging = mkdtempSync(join(cache, "build-"));
  try {
    for (const name of crates) {
      const pkg = packages.find(entry => entry.name === name && entry.version === "0.10.1" && entry.source?.startsWith("registry+"));
      if (!pkg) throw new Error(`Expected published ${name} 0.10.1. Recheck scripts/lib/nsh-web.patch when updating NSH.`);
      cpSync(dirname(pkg.manifest_path), join(staging, "crates", name), { recursive: true });
    }
    execFileSync("git", [
      "apply", "--no-index", "--directory=" + relative(root, staging), "scripts/lib/nsh-web.patch",
    ], { cwd: root, stdio: "inherit" });
    try {
      renameSync(join(staging, "crates"), destination);
    } catch (error) {
      if (error.code !== "ENOTEMPTY" && error.code !== "EEXIST") throw error;
    }
  } finally {
    rmSync(staging, { recursive: true, force: true });
  }
}

if (!existsSync(destination)) prepare();
process.stdout.write(JSON.stringify(crates.map(name => join(destination, name))));
