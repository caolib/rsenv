# Settings page: interface, sensitive fields, export folder, backups, import, and diff

config-interface = Interface
config-language = Language
config-theme = Theme
config-theme-system = System
config-theme-light = Light
config-theme-dark = Dark
config-accent = Accent
config-apply = Apply
config-default = Default
config-invalid-color = Invalid color. Example: #2563eb
config-font = Font
config-font-placeholder = e.g. Microsoft YaHei UI
config-font-saved = Font saved. Restart to apply.
config-font-reset = Default font restored. Restart to apply.
config-font-hint = Comma-separate multiple fonts. Restart to apply.

config-sensitive = Sensitive Fields
config-sensitive-enable = Mask sensitive values
config-sensitive-hint = Masks values over 10 characters when the variable name contains a keyword (case-insensitive).
config-keyword-placeholder = Add keyword, e.g. private_key
config-keyword-add = Add Keyword
config-keyword-empty = Enter a keyword
config-keyword-exists = Keyword already exists

config-export = Export Folder
config-export-placeholder = Not set (default: Documents\rsenv-backups)
config-select = Select
config-export-choose = Choose Export Folder
config-open = Open
config-open-folder-failed = Cannot open folder
config-clear = Clear
config-export-none = No Export Folder
config-export-none-hint = No export folder set. Changes won't be backed up automatically.
config-export-use-default = Use Default
config-export-default-set = Export folder set

config-backups = Backups
config-backups-max = Max backups
config-backups-max-hint = Older backups move to the Recycle Bin beyond this limit (initial backup excluded)
config-export-backup = Export Backup
config-import-backup = Import Backup
config-import-choose = Select Backup File
config-json-filter = JSON Backup
config-backup-list = Backups ({ $count })
config-time-relative = Relative
config-time-full = Full
config-open-folder = Open Folder
config-refresh = Refresh
config-cleanup = Clean Up
config-loading = Loading backups…
config-empty-error = Folder missing or unreadable.
config-empty = No backups in this folder yet.
config-per-page = { $count } / page
config-col-time = Time
config-col-type = Type
config-col-vars = Variables
config-col-size = Size
config-col-actions = Actions
config-kind-initial = Initial
config-kind-before-import = Pre-import
config-kind-auto = Auto
config-kind-manual = Manual
config-kind-other = Other
config-backup-summary = { $system } system · { $user } user · Path { $system_path } / { $user_path }
config-diff = Diff
config-import = Import
config-diff-title = Diff: { $name }
config-read-failed = Failed to read backup

config-cleanup-title = Remove Duplicate Backups
config-cleanup-desc = Move older backups with identical settings to the Recycle Bin?
config-cleanup-confirm = Remove

config-import-title = Import Backup
config-import-mode = Import Mode
config-import-overwrite = Overwrite
config-import-incremental = Incremental
config-import-overwrite-desc = Overwrite: replace settings, alternatives, groups, and disabled list, and write all backup variables (extra current variables are kept).
config-import-incremental-desc = Incremental: add missing items only; merge Path entries; keep existing groups and alternatives.
config-import-backup-hint = Current settings are backed up automatically before import.
config-import-summary = Summary
config-op-system-set = [System] Set { $name } = { $value }
config-op-system-delete = [System] Delete { $name }
config-op-user-set = [User] Set { $name } = { $value }
config-op-user-delete = [User] Delete { $name }
config-registry-ops = Registry Changes ({ $count })
config-registry-none = No registry changes
config-cancel = Cancel
config-import-confirm = Import
config-import-success-overwrite = Import complete (overwrite)
config-import-success-incremental = Import complete (incremental)

config-diff-path = Path Variable Diff
config-diff-other = Other Changes
config-diff-hint = Red: removed or replaced in current. Green: added or replaced in backup.
config-close = Close
config-select-all = Select all
config-delete-selected = Delete Selected ({ $count })
config-delete = Delete
config-delete-title = Delete Backups
config-delete-desc-one = Move backup "{ $name }" to the Recycle Bin?
config-delete-desc-many = Move { $count } backups to the Recycle Bin?
config-delete-confirm = Delete
config-deleted = Deleted { $count } backups
config-delete-failed = Failed to delete backups
