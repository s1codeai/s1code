# Pi RPC recordings

These JSONL files record stdio from `@earendil-works/pi-coding-agent@1.8.0` and
`@mariozechner/pi-coding-agent@0.73.1`. Each row contains a sent request or a
received frame. Both CLIs ran with `--mode rpc --offline --no-session` in a
temporary project with a separate agent directory. The turn capture also
disables skills and context files.

- `command-*.jsonl` uses an extension with a no-op `/s1-record` command. It
  captures command acknowledgements, idle state and the id-less legacy
  unknown-command error.
- `turn-*.jsonl` uses the s1code extension and a local mock server. It
  serves an annotated read-only MCP tool and three scripted OpenAI-compatible
  streaming responses: an MCP lookup, a shell call denied over RPC, and final
  text. It uses a dummy API key and the model ID `org/model`.

The recordings replace ephemeral session and confirmation IDs, local paths
and endpoint addresses. They contain no live authentication data.
