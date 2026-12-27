# PowerShell 7. The virgl VM and the original CPU VM have separate sockets.
$ErrorActionPreference = 'Stop'
if ($args.Count -eq 1 -and $args[0] -in @('sessions','load')) {
    $report = $args[0].ToLowerInvariant()
    & wsl.exe --distribution Ubuntu --cd "$PSScriptRoot" -- python3 -B vm.py - $report
    if ($LASTEXITCODE -ne 0 -or $report -eq 'sessions') { exit $LASTEXITCODE }
    $smi = Get-Command nvidia-smi.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($smi) {
        Write-Output 'Host NVIDIA GPU totals across all applications'
        & $smi.Source '--query-gpu=name,utilization.gpu,memory.used,memory.total' '--format=csv'
        if ($LASTEXITCODE -ne 0) { Write-Warning 'Host GPU statistics unavailable.' }
    }
    exit 0
}
$edition = 'dev'
$viewerMode = '--gpu'
if ($args.Count -and $args[0] -cin @('inbox','rename','preview','demo')) {
    $edition = $args[0]
    $viewerMode = "--$edition"
    $args = @($args | Select-Object -Skip 1)
}
$loginUid = (& wsl.exe --distribution Ubuntu -- id -u).Trim()
if ($LASTEXITCODE -ne 0 -or $loginUid -notmatch '^[1-9][0-9]*$') {
    throw 'Ubuntu WSL needs a non-root default login to run the GPU viewer.'
}
function Invoke-TandemGpu {
    & wsl.exe --distribution Ubuntu --user root --cd "$PSScriptRoot" -- env "TANDEM_DEV_UID=$loginUid" "TANDEM_GPU_EDITION=$edition" bash ./gpu.sh @args
}
if ($args.Count -eq 0) { $args = @('open') }
if ($edition -in @('preview','demo') -and $args.Count -eq 1 -and $args[0] -eq 'password') {
    $pythonw = Join-Path (Split-Path -Parent (Get-Command python.exe).Source) 'pythonw.exe'
    Start-Process -FilePath $pythonw -WorkingDirectory $PSScriptRoot -ArgumentList '-B','graphics/vm_help.py',$edition -WindowStyle Normal
    exit 0
}
if ($args[0] -notin @('open', 'view')) {
    Invoke-TandemGpu @args
    exit $LASTEXITCODE
}
$python = (Get-Command python.exe).Source
$pythonw = Join-Path (Split-Path -Parent $python) 'pythonw.exe'
& $python -c 'import tkinter, PIL.ImageTk'
if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $pythonw)) {
    throw 'The GPU viewer requires Windows Python with Tk and Pillow.'
}
Invoke-TandemGpu info *> $null
if ($LASTEXITCODE -ne 0) {
    if ($args[0] -eq 'view') { throw 'No GPU VM is running. Start it first.' }
    Invoke-TandemGpu open-headless
    if ($LASTEXITCODE -ne 0) { throw 'Unable to start the GPU VM.' }
}
Invoke-TandemGpu check
if ($LASTEXITCODE -ne 0) { throw 'The GPU desktop is not ready. Check gpu.ps1 logs.' }
Start-Process -FilePath $pythonw -WorkingDirectory $PSScriptRoot -ArgumentList 'viewer.pyw', $viewerMode -WindowStyle Normal
