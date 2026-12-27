# PowerShell 7. Keep Windows and Linux argument boundaries intact.
$ErrorActionPreference = 'Stop'
if ($args.Count -eq 0) {
    $args = @('gui')
}
$linuxUid = (& wsl.exe --distribution Ubuntu -- id -u).Trim()
if ($LASTEXITCODE -ne 0 -or $linuxUid -notmatch '^[1-9][0-9]*$') {
    throw "Ubuntu WSL needs a non-root default login to run this launcher."
}
& wsl.exe --distribution Ubuntu --user root --cd "$PSScriptRoot" -- bash ./launch.sh $linuxUid @args
exit $LASTEXITCODE
