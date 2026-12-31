# Recording tool traces

Records what a real agent sends, for the driver tests. Uses the agents signed in on this machine. Each run gets a fresh copy of two files. The marker count starts at 3, one lowercase marker is left after the edit, and the failing command exits with 7.

```sh
cargo build -p s1-daemon
trace_dir=$(mktemp -d /tmp/s1t.XXXXXX)
export S1_HOME="$trace_dir/home"
target/debug/s1-daemon serve &
trace_pid=$!
for agent in claude codex; do
  cp -R evals/tool-trace/workspace "$trace_dir/$agent"
  target/debug/s1-daemon chat --approve once --agent "$agent" --project "$trace_dir/$agent" "$(cat evals/tool-trace/prompt.txt)"
done
kill "$trace_pid"
wait "$trace_pid"
```

- Wait until the daemon reports its socket before you start the loop.
- The events are in the temporary database. Replace IDs, paths and times with placeholders before a recording becomes a fixture.
- `python3 evals/tool-trace/record_acp.py > agy-tool-calls.jsonl` records `agy` over ACP. It asks for permissions on stderr.

| Fixture | Replay |
| :--- | :--- |
| ACP tool calls | `cargo test -p s1-acp --test replay` |
| Side chats | `cargo test -p s1-daemon --test side_chat recorded_side_chats_replay_in_separate_threads` |
| Codex web search | `cargo test -p s1-codex recorded_web_search_keeps_result_title_url_and_snippet` |
| ACP plans | `cargo test -p s1-provider replays_standard_plan_updates` |
