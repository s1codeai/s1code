# Tool trace exercise

Run from the repository root with the locally authenticated agents. Each run uses a fresh copy of the same two files. The initial case-sensitive marker count is three. After uppercasing the first two lines, one lowercase marker remains. The expected failing command exits with status 7.

```sh
cargo build -p s1-daemon
trace_dir=$(mktemp -d /tmp/s1t.XXXXXX)
export S1_HOME="$trace_dir/home"
target/debug/s1-daemon serve &
trace_pid=$!
```

`s1-daemon` derives the socket path at `$S1_HOME/run/daemon.sock` (it ignores `S1_SOCKET`; pass the same `--socket` flag to both `serve` and `chat` if you need a custom path). After the daemon reports its listening socket, run the turns and stop the recorded process.

```sh
for agent in claude codex; do
  cp -R evals/tool-trace/workspace "$trace_dir/$agent"
  target/debug/s1-daemon chat --approve once --agent "$agent" --project "$trace_dir/$agent" "$(cat evals/tool-trace/prompt.txt)"
done
kill "$trace_pid"
wait "$trace_pid"
```

The daemon persists normalized events in the temporary database. Recorded fetch and exit-7 events exercise the native bridge in its Rust tests. The conversation replay also includes the Claude `Agent` result titled “Independent marker count” and the Codex exit-7 result before the final answer. Their item IDs, tool descriptions and outcomes come from those recordings. Their turn ID, working directory and event time are adapted to the parser fixture. Regenerating the base parser recording alone omits these two supplemental events. The ACP fixture contains the standard fields from four successive agy updates for the same edit. Replay it with `cargo test -p s1-provider --test acp_trace`. Agent permission settings, tool availability and model choices affect which actions appear.

Run `python3 evals/tool-trace/record_acp.py > agy-tool-calls.jsonl` to exercise agy over ACP stdio in its own temporary workspace. Permission prompts go to stderr and accept a single-use answer from stdin. The recorder writes the public tool call fields and identifies successive updates by tool call ID.
