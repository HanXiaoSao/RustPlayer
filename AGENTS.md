# Agent 须知（本仓库）

RustPlayer · Windows 本地 FLAC 播放器 · Rust + Win32 + GDI+ 自绘 · 版本 0.0.1（勿改）

## 铁律

1. **不要执行 `cargo build` / `cargo check` / `cargo run` / 任何测试**。维护者自己接管终端。
   你只写代码 + 说明「请跑什么命令」。允许静态自检（读文件、grep、括号与 import 审计）。
2. **不要改版本号**（`Cargo.toml` / `Cargo.lock` / tag）。只有明确要求时才动。
3. **`src/audio.rs`、`src/flac.rs`、`src/lyrics.rs` 保持零 UI / 零 GDI 依赖**（只允许 std / cpal / symphonia）。
4. **不要顺手重构。** 没被授权就只改与当前缺陷直接相关的行。
5. **不要动** `.workbuddy/`（项目记忆）、`target/`、`test_flac100/`。

## 先读这些

| 文档 | 内容 |
|---|---|
| `docs/AGENT_HANDOFF.md` | **接手必读**：现状、任务顺序、代码地图、常见坑、沟通方式 |
| `docs/BACKLOG.md` | P0 九条待修（含定位与修法）、P1/P2/P3、验收清单 |
| `docs/ARCHITECTURE.md` | 分层、线程、绘制管线、布局、架构债 |
| `README.md` | 项目概况、构建运行、配置格式 |

## 当前任务

`docs/BACKLOG.md` 的 P0 清单，建议顺序 P0-2 → P0-1 → P0-3 → P0-6 → 其余。
每修完一条，同步更新该文档里的状态标记。

## 构建（维护者执行）

```bash
cargo check
cargo run --release
cargo run --release -- "D:\Music\某目录"
```
