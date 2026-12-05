# 工具轨迹录制

在仓库根目录用本机已登录的 Agent 运行。每次运行都使用同样两个文件的全新副本。初始时区分大小写的标记计数为 3；把前两行转成大写后，剩下一个小写标记。预期失败的命令以状态码 7 退出。

```sh
cargo build -p s1-daemon
trace_dir=$(mktemp -d /tmp/s1t.XXXXXX)
export S1_HOME="$trace_dir/home"
target/debug/s1-daemon serve &
trace_pid=$!
```

`s1-daemon` 把 socket 路径定为 `$S1_HOME/run/daemon.sock`（它不读 `S1_SOCKET`；需要自定义路径时，给 `serve` 和 `chat` 传同一个 `--socket`）。Daemon 报告监听的 socket 后，运行各轮对话，再停掉记录下的进程。

```sh
for agent in claude codex; do
  cp -R evals/tool-trace/workspace "$trace_dir/$agent"
  target/debug/s1-daemon chat --approve once --agent "$agent" --project "$trace_dir/$agent" "$(cat evals/tool-trace/prompt.txt)"
done
kill "$trace_pid"
wait "$trace_pid"
```

Daemon 把归一化后的事件持久化在临时数据库里。录到的 fetch 与退出码 7 事件在原生桥接的 Rust 测试中使用。对话回放还包含 Claude 标题为「Independent marker count」的 `Agent` 结果，以及最终回答前 Codex 的退出码 7 结果。它们的条目 ID、工具描述和结果来自这些录制；轮次 ID、工作目录和事件时间按解析器 fixture 调整。只重新生成基础解析器录制会漏掉这两条补充事件。ACP fixture 包含 agy 针对同一次编辑连续四次更新中的标准字段，用 `cargo test -p s1-provider --test acp_trace` 回放。Agent 的权限设置、可用工具和模型选择会影响出现哪些动作。

运行 `python3 evals/tool-trace/record_acp.py > agy-tool-calls.jsonl`，在独立的临时工作区里通过 ACP stdio 驱动 agy。权限提示写到 stderr，从 stdin 读取一次性的回答。录制器输出公开的工具调用字段，并按工具调用 ID 识别连续更新。

## 侧聊与网页搜索

侧聊录制在三套独立的临时工作区内通过本机 Daemon 完成。用 `message.send` 完成父线程首轮，再用 `thread.fork` 创建侧聊并提问，通过标准输入的 provider 报文核对实际前言。三家都正确回答 `COBALT`，并各自建立独立的原生会话；SQLite 中的父线程只在原轮结束后追加检查点事件。回放用 `cargo test -p s1-daemon --test side_chat recorded_side_chats_replay_in_separate_threads`，fixture 中的父线程标识已替换为占位符。

另从真实 Codex 的 `item/completed` 报文保留一个网页搜索结果，用 `cargo test -p s1-codex recorded_web_search_keeps_result_title_url_and_snippet` 验证标题、链接和摘要的投影。

本机 agy 的待办操作发出的是 `kind: other` 的 `update_steps` 工具调用。标准 ACP `plan` 通知由 `cargo test -p s1-provider replays_standard_plan_updates` 覆盖，三种状态沿用 ACP 字段。
