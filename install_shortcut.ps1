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
    -MultipleInstances Parallel

Register-ScheduledTask `
    -TaskName $taskName `
    -Action $action `
    -Trigger $trigger `
    -Principal $principal `
    -Settings $settings `
    -Description "VK-Cool Lite AIO LCD Controller (Elevated for PawnIO CPU temperature)" `
    -Force | Out-Null

# Create Desktop shortcut that triggers the task silently without UAC prompt or console flash
# Write to ASCII temp path first then Move-Item (avoids WScript.Shell ANSI codepage failures on Chinese OneDrive Desktop paths)
$tmpShortcut = Join-Path $env:TEMP "VK-Cool-Lite.lnk"
$wsh = New-Object -ComObject WScript.Shell
$lnk = $wsh.CreateShortcut($tmpShortcut)
$lnk.TargetPath = "$env:SystemRoot\System32\schtasks.exe"
$lnk.Arguments = "/run /tn `"$taskName`""
$lnk.WorkingDirectory = $installDir
$lnk.IconLocation = "$destExe,0"
$lnk.WindowStyle = 7  # Minimized (prevents console window flash)
$lnk.Description = "VK-Cool Lite (Zero-GPU AIO LCD Controller)"
$lnk.Save()
Move-Item -Path $tmpShortcut -Destination $shortcutPath -Force

# Refresh Windows Shell icon cache so updated icon renders immediately on Desktop
Start-Process -FilePath "$env:SystemRoot\System32\ie4uinit.exe" -ArgumentList "-show" -NoNewWindow -ErrorAction SilentlyContinue

Start-ScheduledTask -TaskName $taskName

Write-Host "Done! Shortcut created at: $shortcutPath" -ForegroundColor Green
