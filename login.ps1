# PowerShell 7. The Windows viewer attaches to QMP before anyone logs in.
$ErrorActionPreference = 'Stop'
if ($args.Count -gt 1) { throw 'Usage: .\login.ps1 [open|view|start|info|check|logs|stop|password]' }
$action = if ($args.Count) { $args[0].ToLowerInvariant() } else { 'open' }
if ($action -notin @('open','view','start','info','check','logs','stop','password')) {
    throw 'Usage: .\login.ps1 [open|view|start|info|check|logs|stop|password]'
}
$window = $action -in @('open','view','password')
if ($window) {
    $python = (Get-Command python.exe -CommandType Application | Select-Object -First 1).Source
    $pythonw = Join-Path (Split-Path -Parent $python) 'pythonw.exe'
    & $python -B -c 'import tkinter, PIL.ImageTk'
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $pythonw -PathType Leaf)) {
        throw 'The login viewer requires Windows Python with Tk and Pillow.'
    }
}
if ($action -eq 'password') {
    Start-Process -FilePath $pythonw -WorkingDirectory $PSScriptRoot -ArgumentList '-B','graphics/vm_help.py','login' -WindowStyle Normal
    exit 0
}
$loginUid = (& wsl.exe --distribution Ubuntu -- id -u).Trim()
if ($LASTEXITCODE -ne 0 -or $loginUid -notmatch '^[1-9][0-9]*$') {
    throw 'Ubuntu WSL needs a non-root default login.'
}
& wsl.exe --distribution Ubuntu --user root --cd "$PSScriptRoot" -- env "TANDEM_DEV_UID=$loginUid" bash ./login.sh $action
if ($LASTEXITCODE -ne 0 -or -not $window) { exit $LASTEXITCODE }
Start-Process -FilePath $pythonw -WorkingDirectory $PSScriptRoot -ArgumentList '-B','viewer.pyw','--login' -WindowStyle Normal
