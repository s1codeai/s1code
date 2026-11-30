import { analyze } from "./analyze.mjs";

for (const file of process.argv.slice(2)) {
  const a = analyze(file);
  console.log(`== ${file}`);
  console.log(
    JSON.stringify({
      methods: a.methods,
      updates: a.updates,
      stop: a.responses["session/prompt"]?.result?.slice(0, 40) ?? a.responses["session/prompt"],
      errors: Object.fromEntries(Object.entries(a.responses).filter(([, v]) => v.error)),
    }),
  );
  for (const p of a.permissions) {
    console.log("  PERM", p.toolCall.kind, JSON.stringify(p.toolCall.title), "keys=" + p.toolCall.keys.join(","), p.options.map((o) => `${o.optionId}|${o.kind}|${o.name}`).join(" ; "));
  }
  for (const t of a.terminals) console.log("  TERM", t.method, t.params);
  for (const t of a.tools) {
    console.log(`  TOOL ${t.toolCallId}`);
    for (const e of t.events) {
      const bits = [e.type === "tool_call" ? "NEW" : "upd", e.status, e.kind, e.name, e.title && JSON.stringify(e.title), e.locations && `loc=${e.locations.length}`, e.content && `content=${e.content.join("+")}`, e.rawInput && `in=${e.rawInput}`, e.rawOutput && `out=${e.rawOutput.replace(/\n/g, "\\n").slice(0, 60)}`, e.meta && `meta=${e.meta.join("+")}`].filter(Boolean);
      console.log("    " + bits.join(" "));
    }
  }
}
