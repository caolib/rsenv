# 配置页：界面、敏感字段、导出位置、备份列表、导入与差异

config-interface = 界面
config-language = 语言
config-theme = 主题
config-theme-system = 跟随系统
config-theme-light = 浅色
config-theme-dark = 深色
config-accent = 主题色
config-apply = 应用
config-default = 默认
config-invalid-color = 颜色无效，示例：#2563eb
config-font = 字体
config-font-placeholder = 如 Microsoft YaHei UI
config-font-saved = 字体已保存，重启生效
config-font-reset = 已恢复默认字体，重启生效
config-font-hint = 多个字体名用逗号分隔，重启生效。

config-sensitive = 敏感字段
config-sensitive-enable = 遮挡敏感值
config-sensitive-hint = 变量名含关键词（不区分大小写）且值超过 10 个字符时遮挡。
config-keyword-placeholder = 添加关键词，如 private_key
config-keyword-add = 添加关键词
config-keyword-empty = 请输入关键词
config-keyword-exists = 关键词已存在

config-export = 导出位置
config-export-placeholder = 未设置（默认：文档\rsenv-backups）
config-select = 选择
config-export-choose = 选择导出文件夹
config-open = 打开
config-open-folder-failed = 无法打开文件夹
config-clear = 清空
config-export-none = 未设置导出位置
config-export-none-hint = 未设置导出目录，变更后不会自动备份。
config-export-use-default = 使用默认位置
config-export-default-set = 已设置默认导出位置

config-backups = 备份文件
config-backups-max = 最多保留备份数
config-backups-max-hint = 超出后将较旧备份移入回收站（首次备份除外）
config-export-backup = 导出备份
config-import-backup = 导入备份
config-import-choose = 选择备份文件
config-json-filter = JSON 备份
config-backup-list = 备份列表（{ $count } 个）
config-time-relative = 相对时间
config-time-full = 完整时间
config-open-folder = 打开文件夹
config-refresh = 刷新
config-cleanup = 清理重复
config-loading = 正在读取备份…
config-empty-error = 文件夹不存在或无法读取。
config-empty = 该文件夹中还没有备份文件。
config-per-page = { $count } 条/页
config-col-time = 时间
config-col-type = 类型
config-col-vars = 变量
config-col-size = 大小
config-col-actions = 操作
config-kind-initial = 首次
config-kind-before-import = 导入前
config-kind-auto = 自动
config-kind-manual = 手动
config-kind-other = 其他
config-backup-summary = 系统 { $system } · 用户 { $user } · Path { $system_path } / { $user_path }
config-diff = 差异
config-import = 导入
config-diff-title = 差异：{ $name }
config-read-failed = 读取备份失败

config-cleanup-title = 清理重复备份
config-cleanup-desc = 将配置相同的旧备份移入回收站？
config-cleanup-confirm = 清理

config-import-title = 导入备份
config-import-mode = 导入模式
config-import-overwrite = 覆盖
config-import-incremental = 增量
config-import-overwrite-desc = 覆盖：用备份替换设置、备用值、变量组和禁用状态，并写入备份中的全部变量（保留当前多余变量）。
config-import-incremental-desc = 增量：只补充缺失项；Path 按项合并，现有变量组和备用值不变。
config-import-backup-hint = 导入前会自动备份当前配置。
config-import-summary = 变更摘要
config-op-system-set = [系统] 设置 { $name } = { $value }
config-op-system-delete = [系统] 删除 { $name }
config-op-user-set = [用户] 设置 { $name } = { $value }
config-op-user-delete = [用户] 删除 { $name }
config-registry-ops = 注册表操作（{ $count } 项）
config-registry-none = 无需写入注册表
config-cancel = 取消
config-import-confirm = 确认导入
config-import-success-overwrite = 导入成功（覆盖）
config-import-success-incremental = 导入成功（增量）

config-diff-path = Path 变量差异
config-diff-other = 其他差异
config-diff-hint = 红色：当前移除或替换；绿色：备份新增或替换。
config-close = 关闭
config-select-all = 全选
config-delete-selected = 删除选中（{ $count }）
config-delete = 删除
config-delete-title = 删除备份
config-delete-desc-one = 将备份“{ $name }”移入回收站？
config-delete-desc-many = 将 { $count } 个备份移入回收站？
config-delete-confirm = 删除
config-deleted = 已删除 { $count } 个备份
config-delete-failed = 删除备份失败
