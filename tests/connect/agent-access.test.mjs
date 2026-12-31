import assert from "node:assert/strict";
import { mkdir, readFile, symlink } from "node:fs/promises";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { peer } from "./peers.mjs";
import { fakeRelay } from "./relay.mjs";
import { observePeer } from "./session.mjs";

test("a normal ACP turn gets machine tools without manual MCP setup and loses access on unlink", { timeout: 45000 }, async (t) => {
  const relay = await fakeRelay();
  t.after(() => relay.close());
  const machine = async () => {
    const instance = await peer(t, relay, false, { signIn: false });
    const admin = await observePeer(instance);
    t.after(admin.close);
    const workspace = instance.home + "/example";
    await mkdir(workspace);
    return { ...instance, ...admin, workspace };
  };
  const source = await machine();
  const target = await machine();
  const agent = fileURLToPath(new URL("./access-agent.mjs", import.meta.url));
  await source.call("settings.update", { provider_instance_mutation: {
    operation: "create", instance_id: "fixture", instance: {
      driver: "acp", config: { binary_path: process.execPath, launch_args: JSON.stringify(agent) },
    },
  } });
  await target.call("project.create", { workspace_root: target.workspace, name: "Remote example" });
  const access = "read-only";
  const issued = await target.call("peer.issue", { label: "ACP test", access });
  const address = (await readFile(target.home + "/remote-listener", "utf8")).trim();
  const { Ok: link } = await source.call("peer.create", {
    access, expected_environment_id: target.environmentId, pairing_code: issued.code, urls: ["http://" + address],
  });
  assert.ok(link?.grant_id);
  const ask = () => source.run("chat", "--agent", "fixture", "--project", source.workspace, "List the linked projects");
  assert.match(await ask(), /Visible remote projects .*Remote example/);
  const result = await source.call("peer.remove", { environment_id: target.environmentId, expected_grant_id: link.grant_id });
  assert.ok(result.removed && result.ended_there);
  assert.match(await ask(), /Visible remote projects \[\]/);
});

test("an agent installed while the service runs answers the next chat command", { timeout: 45000 }, async (t) => {
  const relay = await fakeRelay();
  t.after(() => relay.close());
  const instance = await peer(t, relay, false, { signIn: false });
  const admin = await observePeer(instance);
  t.after(admin.close);
  const program = instance.home + "/late-agent";
  await admin.call("settings.update", { provider_instance_mutation: {
    operation: "create", instance_id: "late", instance: {
      driver: "acp", config: {
        binary_path: program, launch_args: JSON.stringify(fileURLToPath(new URL("./access-agent.mjs", import.meta.url))),
      },
    },
  } });
  const ask = () => instance.run("chat", "--agent", "late", "--project", instance.home, "List the linked projects");
  await assert.rejects(ask(), /agent late is not installed/);
  await symlink(process.execPath, program);
  assert.match(await ask(), /Visible remote projects \[\]/);
});
