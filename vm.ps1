# PowerShell 7. Keep Windows and Linux argument boundaries intact.
$ErrorActionPreference = 'Stop'
if ($args.Count -eq 0) {
    $args = @('gui')
}
if ($args[0] -eq 'view') {
    $python = (Get-Command python.exe).Source
    $pythonw = Join-Path (Split-Path -Parent $python) 'pythonw.exe'
    & $python -c 'import tkinter, PIL.ImageTk'
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $pythonw)) {
        throw 'The local viewer requires Windows Python with Tk and Pillow.'
    }
    & wsl.exe --distribution Ubuntu --cd "$PSScriptRoot" -- bash ./vm.sh info
    if ($LASTEXITCODE -ne 0) {
        throw 'Start or resume a VM before attaching the display.'
    }
    Start-Process -FilePath $pythonw -WorkingDirectory $PSScriptRoot -ArgumentList 'viewer.pyw' -WindowStyle Normal
    exit 0
}
$linuxUid = (& wsl.exe --distribution Ubuntu -- id -u).Trim()
if ($LASTEXITCODE -ne 0 -or $linuxUid -notmatch '^[1-9][0-9]*$') {
    throw "Ubuntu WSL needs a non-root default login to run this launcher."
}
& wsl.exe --distribution Ubuntu --user root --cd "$PSScriptRoot" -- bash ./launch.sh $linuxUid @args
exit $LASTEXITCODE
