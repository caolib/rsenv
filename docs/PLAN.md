# rsenv — Rust + CPUI 重构规划

基于 `C:\code\Vue\utools-projs\env-manager`（Vue 3 + ZTools 插件，v0.9.0）重构为独立 Windows 桌面应用。
范围：完整桌面应用，功能对齐现有插件，不依赖 uTools/ZTools。

## 技术选型

- GUI：CPUI 0.4.3（`cpui = "=0.4.3"`，Apache-2.0，即时模式，CPU 渲染，Rust 1.89+ / edition 2024）。版本较新，**锁定版本**，M0 先做 PoC。
- 平台：`windows-sys`（注册表、TokenElevation、ShellExecuteW、SendMessageTimeoutW）。
- 其他：`serde`/`serde_json`、`trash`、`url`、`dirs`、`chrono`、`thiserror`、`anyhow`。

## 模块结构

```
C:\code\rust\rsenv
├─ Cargo.toml
├─ docs/PLAN.md
└─ src/
   ├─ main.rs              # 入口 + `--elevated` 提权子命令
   ├─ app.rs               # App state、页面路由、主题、后台任务轮询
   ├─ ui/                  # cpui 即时模式视图
   │   ├─ home.rs  group.rs  config.rs
   │   └─ widgets/         # env_card, path_table, var_modal, diff_view, confirm 等
   ├─ core/                # 可单测业务逻辑（不依赖 UI）
   │   ├─ model.rs         # EnvVar/Scope/Settings/Group/Scheme/Alternative/BackupConfig
   │   ├─ registry.rs      # 注册表读写（保留 REG_SZ/REG_EXPAND_SZ 类型）
   │   ├─ elevation.rs     # 管理员检测 + runas 提权 helper
   │   ├─ path_var.rs      # 统一 Path 判定规则、路径检测、%VAR% 展开
   │   ├─ diff.rs          # LCS diff、备份规范化
   │   ├─ backup.rs        # 备份构建/轮转/列表/导入合并/清重复
   │   └─ store.rs         # JSON 持久化（%APPDATA%\rsenv\）
   └─ platform/            # 广播 WM_SETTINGCHANGE、回收站、explorer、单实例
```

## 功能清单（对齐旧版）

- **主页**：系统/用户环境变量 + Path 变量分面板；卡片/表格双布局；页内搜索+高亮；添加/编辑弹窗（KV 快捷输入 `KEY=VALUE`、备用值、启用/禁用、UAC 提示）；删除；敏感值截断；复制；打开路径/URL；全局路径检测；首次使用引导。
- **Path 编辑**：分行表格编辑、去重、存在性检测、缺失清理、保存前 diff 确认、分页持久化。
- **变量组**：组 CRUD、方案 CRUD/复制/切换/应用、自动补全候选、管理员权限（系统组方案也走提权）。
- **配置**：主题三态+跟随系统、主题色、字体、敏感字段开关与关键词、默认导出目录、备份最大保留数、备份列表、导出、覆盖/增量导入+差异展示、重复清理。
- **备份/差异**：备份 JSON 兼容旧格式（version 1.2.0）；导入旧插件导出的备份完成数据迁移；LCS 行级 diff、Path 逐项 diff、规范化去重。

## 关键设计决策

- **提权**：不用 PowerShell 脚本。同一 exe 的 `--elevated apply <临时JSON>` 子命令经 `ShellExecuteExW("runas")` 启动，批量操作只弹一次 UAC；用户取消按 `ERROR_CANCELLED(1223)` 识别。
- **生效**：写入后广播 `WM_SETTINGCHANGE("Environment")`（旧版缺失），提权 helper 内也广播。
- **持久化**：`%APPDATA%\rsenv\*.json`（settings/groups/alternatives/disabled/panels/ui-state），键名重新设计；旧数据通过导出备份 JSON 导入迁移。
- **UI**：搜索框放应用内（旧版依赖 uTools 子输入框）；长列表用 `ui.list` 虚拟化；动态项用 `ui.key`；`ui` 回调中不做副作用（cpui 一帧可能运行两次）；Windows 使用系统标题栏（CPUI 自绘标题栏暂不支持 Windows）。
- **修复项**：Path 变量判定统一一处规则；GroupView 系统方案也走提权；覆盖导入保持现语义并标注为"只覆盖、不删除多余项"。

## 里程碑

| 阶段 | 内容 | 验收 |
|---|---|---|
| M0 PoC | cpui 工程、中文/IME、深色主题、虚拟列表、文件对话框、打包 nsis | 能编译运行并打出安装包 |
| M1 核心层 | registry、管理员检测、提权 helper、广播、store、model、单测 | 单测覆盖注册表 CRUD/批量/取消 |
| M2 主页 MVP | 列表展示、搜索高亮、添加/编辑/删除、KV、Path 分行编辑、禁用、复制、打开路径/URL、布局切换 | 与旧插件主流程等价 |
| M3 配置与备份 | settings 页、导出/列出/轮转/清理重复、导入（覆盖/增量）、diff 展示 | 可导入旧插件备份，diff 正确 |
| M4 变量组与备用值 | 组/方案 CRUD 与应用、备用值联动、自动备份 | 系统组方案触发 UAC 成功 |
| M5 完善 | 路径检测、首次引导、图标、单实例/（可选）托盘、打包、文案审查 | 安装包完整可用 |

## 风险

1. CPUI 0.4.3 极新（2026-11 首发），0.x API 可能破坏；锁定 `=0.4.3`，若关键控件缺口再评估 Tauri/egui。
2. CPU 渲染：环境变量数量通常百级，风险低；长列表虚拟化 + 高 DPI 实测。
3. Windows 自绘标题栏缺失：使用系统标题栏。
4. 提权 helper 边界：用临时 JSON 传参，避免命令行转义问题；完成后清理。
