---
name: run-rsenv
description: 启动、停止、热重载 rsenv。用户要求运行项目、刷新运行中的应用、查看运行日志或停止应用时使用。仅当前项目生效。
---

# run-rsenv

通过 **Herdr Core**（`hc`）托管 `scripts/dev.mjs`（Node.js），不依赖第三方包。终端带 `rsenv.project` / `rsenv.role=run` 标签并按项目路径归属；同名终端复用，不重复创建。也可在普通终端直接运行 `./dev` 或 `dev.cmd`（前景交互，按 R 重新编译并重启，按 Q 退出）。

所有命令在仓库根目录执行，入口为 `.claude/skills/run-rsenv/driver.mjs`。需要 Node.js ≥ 18、Cargo 与可用的 Herdr Core。热重载依赖运行在 Herdr 终端中的 `scripts/dev.mjs`；`r` 通过 `target/rsenv-dev.trigger` 触发它重新编译并重启应用，编译失败不重启。

会话结束时由 `.claude/settings.json` 的 Stop hook 检查代码是否有变更（仅 `.rs`、`.toml`、`Cargo.lock`、`build.rs`，排除 `docs/` 与 `.claude/`），有变更才发送 `r`；不冷启动、不重试。

## 操作流程

1. `node .claude/skills/run-rsenv/driver.mjs has`
   - `ALIVE` / 退出码 0：已有托管进程，继续。
   - `DEAD` / 退出码 1：按需 `status` / `log` 排查；仅在用户明确要求启动后执行 `start`。代码修改本身不授权冷启动。
   - 退出码 2：`hc` 调用失败，先处理实际错误。
2. 需要手动刷新时执行 `reload --yes`，等待本次新增输出出现 `[dev] 就绪` 才表示重启成功。
3. 编译失败看输出，不重复发键。

## 命令

```bash
node .claude/skills/run-rsenv/driver.mjs has
node .claude/skills/run-rsenv/driver.mjs status
node .claude/skills/run-rsenv/driver.mjs log 60
node .claude/skills/run-rsenv/driver.mjs start
node .claude/skills/run-rsenv/driver.mjs start --wait
node .claude/skills/run-rsenv/driver.mjs reload --yes
node .claude/skills/run-rsenv/driver.mjs stop --yes
node .claude/skills/run-rsenv/driver.mjs send r
```

- `start` 默认异步返回；`--wait` 等到出现 `[dev] 就绪`（最多 5 分钟）。
- `reload` / `restart` 发 `r`，等待本次编译完成（最多 3 分钟）；未带 `--yes` 只预览。
- `stop` 先发送退出触发让 `dev.mjs` 关闭应用，超时才强制结束终端并清理记录。
- 人工前景模式：`./dev`（Git Bash）或 `dev.cmd`（Windows 终端）。

## 故障

- `DEAD` 但应用窗口还在：可能是旧进程占用，`stop --yes` 清理后重新 `start`。
- 编译失败：看 `log`；修复后 hook 或 `reload --yes` 会自动重试。
- 修改 `scripts/dev.mjs` 本身后需要 `stop --yes` 再 `start`，`r` 不会重载正在运行的脚本。
