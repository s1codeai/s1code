import assert from "node:assert/strict";
import { execFile, spawn } from "node:child_process";
import { createHash, generateKeyPairSync, randomUUID, sign } from "node:crypto";
import { once } from "node:events";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import test from "node:test";
import { session as openSession } from "./session.mjs";
import { fakeRelay } from "./relay.mjs";

const binary = process.env.S1_CONNECT_TEST_BINARY ?? fileURLToPath(new URL("../../target/debug/s1-daemon", import.meta.url));
const connector = fileURLToPath(new URL("./cloudflared.mjs", import.meta.url));
const hash = value => createHash("sha256").update(value).digest("base64url");
const base64 = value => Buffer.from(JSON.stringify(value)).toString("base64url");

function device() {
  const keys = generateKeyPairSync("ec", {namedCurve:"P-256"});
  const jwk = keys.publicKey.export({format:"jwk"});
  return (url, token, method="POST") => {
    const claims = {htu:url, htm:method, iat:Math.floor(Date.now()/1000), jti:randomUUID(), ...(token ? {ath:hash(token)} : {})};
    const input = base64({alg:"ES256", typ:"dpop+jwt", jwk}) + "." + base64(claims);
    return input + "." + sign("sha256", Buffer.from(input), {key:keys.privateKey, dsaEncoding:"ieee-p1363"}).toString("base64url");
  };
}

async function peer(t, relay) {
  const home = await mkdtemp("/tmp/s1-connect-");
  const env = {...process.env, S1_HOME:home, S1_SOCKET:home + "/d.sock", S1_CLOUDFLARED:connector, S1_FAKE_AGENT:"1",
    S1CODE_RELAY_URL:relay.issuer, S1CODE_CLERK_URL:relay.issuer, S1CODE_CLERK_CLIENT_ID:"s1-cli", S1_REMOTE_BIND:"127.0.0.1:0", S1_LOG:"info"};
  const args = ["--socket", env.S1_SOCKET];
  const proc = spawn(binary, [...args, "serve"], {env, stdio:["ignore","ignore","pipe"]});
  const exited = once(proc, "exit");
  t.after(async () => {proc.kill(); await exited; await rm(home, {recursive:true,force:true});});
  const lines = createInterface({input:proc.stderr});
  let listening = false;
  for await (const line of lines) {
    if (line.includes("remote origin listening")) {listening=true;break;}
  }
  assert.ok(listening);
  const cmd = async (...command) => (await promisify(execFile)(binary, [...args, "connect", ...command], {env})).stdout;
  const login = spawn(binary, [...args,"connect","login"], {env,stdio:["ignore","pipe","pipe"]});
  const done = once(login, "exit");
  for await (const line of createInterface({input:login.stdout})) {
    if (line.startsWith("User code: ")) relay.approveLogin(line.slice("User code: ".length));
  }
  assert.equal((await done)[0],0);
  return {home,cmd};
}

test("a linked daemon gates Connect grants, signs callbacks and withdraws sessions", {timeout:30000}, async t => {
  const relay=await fakeRelay();
  t.after(()=>relay.close());
  const [host, viewer]=await Promise.all([peer(t,relay),peer(t,relay)]);
  const linked=JSON.parse(await host.cmd("link"));
  await relay.untilReady(linked.environment_id);
  assert.equal((await fetch(linked.endpoint + "/mcp")).status,404);
  assert.equal((await fetch(linked.endpoint + "/api/s1-connect/health",{method:"POST",body:JSON.stringify({proof:"bad"})})).status,401);
  const account=JSON.parse(await readFile(viewer.home + "/secrets/connect-account.json","utf8"));
  const key=device();
  const url=relay.issuer + "/v1/client/dpop-token";
  const scope="environment:connect environment:status";
  const access=await (await fetch(url,{method:"POST",headers:{dpop:key(url)},body:new URLSearchParams({
    grant_type:"urn:ietf:params:oauth:grant-type:token-exchange",subject_token_type:"urn:ietf:params:oauth:token-type:access_token",
    resource:relay.issuer,client_id:"s1-native",subject_token:account.access,scope,requested_token_type:"urn:ietf:params:oauth:token-type:access_token"})})).json();
  const broker=async op=>{
    const url=relay.issuer+"/v1/environments/"+linked.environment_id+"/"+op;
    const res=await fetch(url,{method:"POST",headers:{dpop:key(url,access.access_token),authorization:"DPoP "+access.access_token,"content-type":"application/json"},body:"{}"});
    assert.equal(res.status,200);
    return res.json();
  };
  assert.equal((await broker("status")).status,"online");
  assert.equal(JSON.parse(await viewer.cmd("list"))[0].environmentId,linked.environment_id);
  assert.equal((await viewer.cmd("join",linked.environment_id)).trim(),linked.environment_id);
  await host.cmd("approval","true");
  const mint=await broker("connect");
  const token=linked.endpoint+"/oauth/token";
  const exchange=async (credential,proof=key,type="urn:s1:params:oauth:token-type:environment-bootstrap")=>fetch(token,{
    method:"POST",headers:{dpop:proof(token)},body:new URLSearchParams({grant_type:"urn:ietf:params:oauth:grant-type:token-exchange",
      requested_token_type:"urn:ietf:params:oauth:token-type:access_token",subject_token_type:type,subject_token:credential,client_label:"Test viewer"})});
  assert.equal((await exchange(mint.credential,device())).status,401);
  assert.equal((await (await exchange(mint.credential)).json()).code,"approval_pending");
  const pending=JSON.parse(await host.cmd("status")).devices;
  assert.equal(pending[0].label,"Test viewer");
  await host.cmd("deny",pending[0].key);
  assert.equal((await exchange(mint.credential)).status,401);
  const next=await broker("connect");
  assert.equal((await exchange(next.credential)).status,403);
  await host.cmd("approve",pending[0].key);
  const session=await (await exchange(next.credential)).json();
  assert.equal(session.token_type,"DPoP");
  assert.equal((await exchange(session.access_token,key,"urn:ietf:params:oauth:token-type:access_token")).status,401);
  const ticketUrl=linked.endpoint+"/api/auth/websocket-ticket/rpc";
  const ticket=()=>fetch(ticketUrl,{method:"POST",headers:{dpop:key(ticketUrl,session.access_token),authorization:"DPoP "+session.access_token}});
  const open=async()=>openSession(linked.endpoint,(await (await ticket()).json()).ticket,key);
  const connection=await open();
  await connection.call("env.subscribe");
  const before=await connection.call("connect.host",{action:"status"});
  const changed=connection.call("connect.wait",before.revision);
  await host.cmd("approval","false");
  await changed;
  const updated=await connection.call("connect.host",{action:"status"});
  assert.notEqual(updated.revision,before.revision);
  assert.equal(updated.require_approval,false);
  const project=await connection.call("project.create",{workspace_root:host.home,name:"Relay approvals"});
  const thread=await connection.call("thread.create",{project_id:project.project_id,agent_id:"fake",model_id:"approvals",permission_mode:"approval-required"});
  await connection.call("message.send",{thread_id:thread.thread_id,client_msg_id:"cm_"+randomUUID(),text:"Check the proposed tool actions"});
  const barrier=await connection.event(m=>m.event?.permission?.thread_id===thread.thread_id);
  relay.invalidate(linked.environment_id);
  await connection.closed;
  await relay.untilReady(linked.environment_id);
  const restored=await open();
  const snapshot=await restored.call("env.subscribe");
  const matches=snapshot.permissions.filter(p=>p.request_id===barrier.event.permission.request_id);
  assert.equal(matches.length,1);
  await restored.call("permission.resolve",{request_id:matches[0].request_id,decision:"allow_once"});
  await host.cmd("revoke",pending[0].key);
  await restored.closed;
  assert.equal((await ticket()).status,401);
  await host.cmd("logout");
  assert.equal(JSON.parse(await host.cmd("unlink")).tunnel,"unlink_pending");
});
