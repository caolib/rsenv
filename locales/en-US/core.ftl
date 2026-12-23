# Core, platform, and background task messages

core-just-now = Just now
core-minutes-ago = { $n } min ago
core-hours-ago = { $n } hr ago
core-days-ago = { $n } d ago
core-prebackup-failed = Pre-import backup failed; import cancelled: { $error }

core-open-failed-code = Open failed (code { $code })
core-path-missing = Path not found: { $path }
core-invalid-url = Invalid URL
core-file-missing = File not found: { $path }
core-trash-failed = Couldn't move to Recycle Bin: { $error }

core-read-failed = Read failed: { $path }
core-invalid-json = Not a valid JSON file
core-invalid-backup-file = Not a valid backup file (missing env_vars)
core-write-failed = Write failed: { $path }
core-no-export-folder = No default export folder set
core-export-not-folder = Export path is not a folder: { $path }
core-create-dir-failed = Couldn't create folder: { $path }
core-folder-missing = Folder not found: { $path }
core-save-failed = Save failed: { $path }
core-config-dir-missing = Couldn't locate %APPDATA%

core-import-settings-overwritten = Settings overwritten
core-import-alternatives-overwritten = Alternatives overwritten
core-import-groups = Groups: { $n }
core-import-vars-written = { $scope } variables written: { $n }
core-import-vars-deleted = { $scope } variables deleted: { $n }
core-import-vars-added = { $scope } variables added: { $added }, paths merged: { $merged }
core-import-summary = Alternatives +{ $alts }, disabled vars +{ $disabled }, groups +{ $groups }

core-uac-cancelled = Cancelled: UAC declined
core-temp-write-failed = Couldn't write temp file: { $error }
core-elevate-failed-detail = Elevated run failed: { $detail }
core-elevate-failed-code = Elevated run failed (exit code { $code })
core-exe-path-failed = Couldn't get executable path: { $error }
core-elevate-launch-failed = Couldn't launch elevated process (code { $code })
core-elevate-no-handle = No elevated process handle
core-elevate-timeout = Elevated process timed out
core-elevate-no-exit-code = Couldn't get elevated process exit code
core-helper-read-failed = Couldn't read operation file: { $error }
core-helper-hash-mismatch = Operation file failed checksum; execution refused
core-helper-parse-failed = Couldn't parse operation file: { $error }

core-reg-open-failed = Couldn't open the { $scope } environment registry key
core-reg-enum-failed = Couldn't enumerate { $scope } environment variables
core-var-name-empty = Variable name can't be empty
core-var-name-whitespace = Variable name can't have leading or trailing spaces
core-var-name-invalid = Variable name can't contain '=', null, or control characters
core-var-name-too-long = Variable name is too long
core-var-value-invalid = Variable value can't contain null characters
core-reg-permission-denied = Permission denied: can't write { $scope } environment variables
core-reg-write-failed = Couldn't write { $scope } environment variables: { $error }
core-reg-rollback-failed = Write failed and rollback was incomplete: { $error }

core-update-parse-failed = Couldn't parse update info: { $error }
core-update-invalid-version = Invalid version: { $version }
core-update-no-asset = No installer in the release
core-update-no-digest = Release asset has no SHA-256 digest
core-update-tool-failed = Couldn't run curl: { $error }
core-update-http-failed = Network request failed (exit code { $code })
core-update-network-failed = Network request failed: { $error }
core-update-write-failed = Couldn't write update file: { $error }
core-update-read-failed = Couldn't read installer: { $error }
core-update-size-mismatch = Installer size mismatch (expected { $expected }, got { $actual })
core-update-hash-mismatch = Installer SHA-256 verification failed
