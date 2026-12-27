# PowerShell 7. CPU and VirGL use separate sessions of the login edition.
$ErrorActionPreference = 'Stop'
$usage = 'Usage: .\login.ps1 [gpu] [build debian13-YYYYMMDD-HHMMSS-XXXXXX] [open|view|start|info|check|logs|wake|stop|password] or .\login.ps1 [gpu] build ID open-online'
$edition = 'login'
$modeArgs = @()
$explicitBuild = $false
if ($args.Count -and $args[0] -eq 'gpu') {
    $edition = 'login-gpu'
    $modeArgs = @('gpu')
    $args = @($args | Select-Object -Skip 1)
}
if ($args.Count -and $args[0] -eq 'build') {
    if ($args.Count -lt 2 -or $args[1] -cnotmatch '\Adebian13-[0-9]{8}-[0-9]{6}-[A-Za-z0-9]{6}\z') {
        throw $usage
    }
    $explicitBuild = $true
    $edition += '-' + $args[1]
    $modeArgs += @('build', $args[1])
    $args = @($args | Select-Object -Skip 2)
}
if ($args.Count -gt 1) { throw $usage }
$action = if ($args.Count) { $args[0].ToLowerInvariant() } else { 'open' }
if ($action -eq 'open-online' -and -not $explicitBuild) { throw $usage }
if ($action -notin @('open','open-online','view','start','info','check','logs','wake','stop','password')) {
    throw $usage
}
$window = $action -in @('open','open-online','view','password')
if ($window) {
    $python = (Get-Command python.exe -CommandType Application | Select-Object -First 1).Source
    $pythonw = Join-Path (Split-Path -Parent $python) 'pythonw.exe'
    & $python -B -c 'import tkinter, PIL.ImageTk'
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $pythonw -PathType Leaf)) {
        throw 'The login viewer requires Windows Python with Tk and Pillow.'
    }
}
if ($action -eq 'password') {
    Start-Process -FilePath $pythonw -WorkingDirectory $PSScriptRoot -ArgumentList '-B','graphics/vm_help.py',$edition -WindowStyle Normal
    exit 0
}
$loginUid = (& wsl.exe --distribution Ubuntu -- id -u).Trim()
if ($LASTEXITCODE -ne 0 -or $loginUid -notmatch '^[1-9][0-9]*$') {
    throw 'Ubuntu WSL needs a non-root default login.'
}
& wsl.exe --distribution Ubuntu --user root --cd "$PSScriptRoot" -- env "TANDEM_DEV_UID=$loginUid" bash ./login.sh @modeArgs $action
if ($LASTEXITCODE -ne 0 -or -not $window) { exit $LASTEXITCODE }
Start-Process -FilePath $pythonw -WorkingDirectory $PSScriptRoot -ArgumentList '-B','viewer.pyw',"--$edition" -WindowStyle Normal
