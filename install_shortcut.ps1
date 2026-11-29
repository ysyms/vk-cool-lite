$ErrorActionPreference = 'Stop'

# Auto-locate vk-cool-lite.exe relative to this script (supports both release zip and source build)
$candidates = @(
    (Join-Path $PSScriptRoot "vk-cool-lite.exe"),
    (Join-Path $PSScriptRoot "src-tauri\target\release\vk-cool-lite.exe")
)
$srcExe = $candidates | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $srcExe) {
    throw "Could not find vk-cool-lite.exe next to this script or in src-tauri\target\release\."
}

$installDir = Join-Path $env:LOCALAPPDATA "VK-Cool-Lite"
$destExe = Join-Path $installDir "vk-cool-lite.exe"
$desktopDir = [Environment]::GetFolderPath('Desktop')
$shortcutPath = Join-Path $desktopDir "VK-Cool Lite.lnk"
$taskName = "VK-Cool-Lite"

New-Item -ItemType Directory -Force -Path $installDir | Out-Null

# Stop any existing running instance before updating binary
Get-Process -Name "vk-cool-lite" -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 400

Copy-Item -Path $srcExe -Destination $destExe -Force

# Register a dedicated highest-privilege Scheduled Task (UAC remains fully enabled for all other apps)
$action = New-ScheduledTaskAction -Execute $destExe -WorkingDirectory $installDir
$trigger = New-ScheduledTaskTrigger -AtLogOn -User $env:USERNAME
$principal = New-ScheduledTaskPrincipal -UserId $env:USERNAME -LogonType Interactive -RunLevel Highest
$settings = New-ScheduledTaskSettingsSet `
    -AllowStartIfOnBatteries `
    -DontStopIfGoingOnBatteries `
    -ExecutionTimeLimit ([TimeSpan]::Zero) `
    -MultipleInstances IgnoreNew

Register-ScheduledTask `
    -TaskName $taskName `
    -Action $action `
    -Trigger $trigger `
    -Principal $principal `
    -Settings $settings `
    -Description "VK-Cool Lite AIO LCD Controller (Elevated for PawnIO CPU temperature)" `
    -Force | Out-Null

# Create Desktop shortcut that triggers the task silently without UAC prompt or console flash
$wsh = New-Object -ComObject WScript.Shell
$lnk = $wsh.CreateShortcut($shortcutPath)
$lnk.TargetPath = "$env:SystemRoot\System32\schtasks.exe"
$lnk.Arguments = "/run /tn `"$taskName`""
$lnk.WorkingDirectory = $installDir
$lnk.IconLocation = "$destExe,0"
$lnk.WindowStyle = 7  # Minimized (prevents console window flash)
$lnk.Description = "启动 VK-Cool Lite（免 UAC 弹窗 · 直读 CPU 温度）"
$lnk.Save()

Start-ScheduledTask -TaskName $taskName

Write-Host "Done! Shortcut created at: $shortcutPath" -ForegroundColor Green
