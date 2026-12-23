# 核心、平台与后台任务文案

core-just-now = 刚刚
core-minutes-ago = { $n } 分钟前
core-hours-ago = { $n } 小时前
core-days-ago = { $n } 天前
core-prebackup-failed = 导入前备份失败，已取消导入：{ $error }

core-open-failed-code = 打开失败（错误码 { $code }）
core-path-missing = 路径不存在：{ $path }
core-invalid-url = 无效的 URL
core-file-missing = 文件不存在：{ $path }
core-trash-failed = 移入回收站失败：{ $error }

core-read-failed = 读取失败：{ $path }
core-invalid-json = 不是有效的 JSON 文件
core-invalid-backup-file = 不是有效的备份文件（缺少 env_vars）
core-write-failed = 写入失败：{ $path }
core-no-export-folder = 未设置默认导出文件夹
core-export-not-folder = 导出路径不是文件夹：{ $path }
core-create-dir-failed = 创建文件夹失败：{ $path }
core-folder-missing = 文件夹不存在：{ $path }
core-save-failed = 保存失败：{ $path }
core-config-dir-missing = 无法定位 %APPDATA% 目录

core-import-settings-overwritten = 设置已覆盖
core-import-alternatives-overwritten = 备用值已覆盖
core-import-groups = 变量组 { $n } 个
core-import-vars-written = { $scope }变量写入 { $n } 个
core-import-vars-deleted = { $scope }变量删除 { $n } 个
core-import-vars-added = { $scope }变量新增 { $added } 个，Path 合并 { $merged } 个
core-import-summary = 备用值 +{ $alts }，禁用变量 +{ $disabled }，变量组 +{ $groups }

core-uac-cancelled = 已取消：用户拒绝 UAC 授权
core-temp-write-failed = 写入临时文件失败：{ $error }
core-elevate-failed-detail = 提权执行失败：{ $detail }
core-elevate-failed-code = 提权执行失败，退出码：{ $code }
core-exe-path-failed = 获取程序路径失败：{ $error }
core-elevate-launch-failed = 启动提权进程失败，错误码：{ $code }
core-elevate-no-handle = 未获得提权进程句柄
core-elevate-timeout = 提权进程超时
core-elevate-no-exit-code = 无法获取提权进程退出码
core-helper-read-failed = 读取操作文件失败：{ $error }
core-helper-hash-mismatch = 操作文件校验失败，已拒绝执行
core-helper-parse-failed = 解析操作文件失败：{ $error }

core-reg-open-failed = 打开{ $scope }环境变量注册表失败
core-reg-enum-failed = 枚举{ $scope }环境变量失败
core-var-name-empty = 变量名不能为空
core-var-name-whitespace = 变量名首尾不能包含空白字符
core-var-name-invalid = 变量名不能包含 '='、空字符或控制字符
core-var-name-too-long = 变量名过长
core-var-value-invalid = 变量值不能包含空字符
core-reg-permission-denied = 权限不足：无法写入{ $scope }环境变量
core-reg-write-failed = 写入{ $scope }环境变量失败：{ $error }
core-reg-rollback-failed = 写入失败且回滚未完全成功：{ $error }

core-update-parse-failed = 解析更新信息失败：{ $error }
core-update-invalid-version = 版本号无效：{ $version }
core-update-no-asset = 发布中没有安装包
core-update-no-digest = 发布资产缺少 SHA-256 校验值
core-update-tool-failed = 无法运行 curl：{ $error }
core-update-http-failed = 网络请求失败（退出码 { $code }）
core-update-network-failed = 网络请求失败：{ $error }
core-update-write-failed = 写入更新文件失败：{ $error }
core-update-read-failed = 读取安装包失败：{ $error }
core-update-size-mismatch = 安装包大小不符（应为 { $expected }，实际 { $actual }）
core-update-hash-mismatch = 安装包 SHA-256 校验失败
