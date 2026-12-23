# Runs outside the application so Windows can replace the running executable.
# Passed with -Command; the parameters come from RSENV_UPDATE_* environment variables.
$ErrorActionPreference = 'Stop'
$ParentId = [int]$env:RSENV_UPDATE_PARENT
$Setup = $env:RSENV_UPDATE_SETUP
$Executable = $env:RSENV_UPDATE_EXE
$Relaunch = $env:RSENV_UPDATE_RELAUNCH
$Expected = $env:RSENV_UPDATE_SHA256
$held = $null
function Get-Sha256([IO.Stream]$stream) {
    $sha = [Security.Cryptography.SHA256]::Create()
    try { -join ($sha.ComputeHash($stream) | ForEach-Object { $_.ToString('x2') }) }
    finally { $sha.Dispose() }
}
# Kept for the catch block: the environment variables are removed before the installer runs.
$Log = if ($Setup) { Join-Path (Split-Path -Parent $Setup) 'install-error.log' }
try {
    # The installer and the relaunched application inherit this environment.
    Remove-Item -Path Env:RSENV_UPDATE_*
    $parent = Get-Process -Id $ParentId -ErrorAction SilentlyContinue
    if ($parent) { $parent.WaitForExit() }
    $directory = Split-Path -Parent $Executable
    # The package was verified when it was downloaded and has sat in the temporary directory
    # since. Open it without write or delete sharing, check it is still those bytes, and keep
    # it open until the installer has finished: nothing can replace it after this check.
    $held = [IO.File]::Open($Setup, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::Read)
    if (-not $Expected -or (Get-Sha256 $held) -ne $Expected.ToLowerInvariant()) {
        throw 'the update package changed after it was verified'
    }
    $before = (Get-FileHash -LiteralPath $Executable -Algorithm SHA256).Hash
    $arguments = "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /DIR=`"$directory`""
    $parameters = @{
        FilePath = $Setup
        ArgumentList = $arguments
        Wait = $true
        PassThru = $true
    }
    # An install under Program Files needs elevation; a per-user install directory is writable.
    $writable = $true
    try {
        $probe = Join-Path $directory '.rsenv-update-probe'
        [IO.File]::WriteAllText($probe, '')
        Remove-Item -LiteralPath $probe -Force
    } catch { $writable = $false }
    if (-not $writable) { $parameters.Verb = 'RunAs' }
    $process = Start-Process @parameters
    if ($process.ExitCode -ne 0) { throw "installer failed with $($process.ExitCode)" }
    # A silent installer skips a file that is still in use and reports success all the same.
    $after = (Get-FileHash -LiteralPath $Executable -Algorithm SHA256).Hash
    if ($after -eq $before) { throw 'the installer left the application unchanged' }
    $held.Dispose()
    if ($Relaunch -eq '1') { Start-Process -FilePath $Executable -WorkingDirectory $directory }
    exit 0
} catch {
    if ($held) { $held.Dispose() }
    # Writing the log must not replace the error being reported.
    if ($Log) {
        try { $_ | Out-String | Set-Content -Path $Log -ErrorAction Stop }
        catch { Write-Error "could not write $Log" -ErrorAction Continue }
    }
    # The user asked for the application to come back: start the copy that is still installed.
    if ($Relaunch -eq '1' -and $Executable -and (Test-Path -LiteralPath $Executable)) {
        try { Start-Process -FilePath $Executable -WorkingDirectory (Split-Path -Parent $Executable) }
        catch { Write-Error 'could not restart the application' -ErrorAction Continue }
    }
    exit 1
}
