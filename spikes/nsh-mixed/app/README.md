# Spike A Demo

一次性 Demo，用来验证 NSH 0.7.2 mixed 模板的边界，结论见 [docs/spikes/spike-a.md](../../../docs/spikes/spike-a.md)。

```sh
nsh check
nsh test
nsh run
nsh test visual/macos.test.tsx --target macos
```

Web 目标需要 `wasm32-unknown-unknown` 与 `llvm-ar`：

```sh
rustup target add wasm32-unknown-unknown
rustup component add llvm-tools
AR_wasm32_unknown_unknown=~/.rustup/toolchains/stable-aarch64-apple-darwin/lib/rustlib/aarch64-apple-darwin/bin/llvm-ar nsh run --target web
```

`visual/` 下的用例在 `app/` 目录运行，截图写到 `../shots/`；headless 运行时截图失败，用例直接跳过。
