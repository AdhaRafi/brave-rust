<#
.SYNOPSIS
    Uninstalls Brave Rust per-user default browser registration, Start Menu shortcut,
    and installed executable (%LOCALAPPDATA%\BraveRust\brave-rust.exe).

.PARAMETER RemoveData
    Also delete the user profile directory (%LOCALAPPDATA%\brave-rust), including
    bookmarks, history, settings, WebView2 profile, and cached adblock lists.
    By default, user profile data is preserved.
#>
[CmdletBinding()]
param(
    [switch]$RemoveData
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Stop-InstalledInstance {
    param([string]$InstalledExePath)

    if (-not (Test-Path -LiteralPath $InstalledExePath)) {
        return
    }

    $normalizedTarget = [System.IO.Path]::GetFullPath($InstalledExePath)
    $running = @(Get-Process -Name 'brave-rust' -ErrorAction SilentlyContinue | Where-Object {
        try {
            $_.Path -and ([System.IO.Path]::GetFullPath($_.Path) -ieq $normalizedTarget)
        } catch {
            $false
        }
    })

    if ($running.Count -eq 0) {
        return
    }

    Write-Host "Stopping running installed Brave Rust instance(s)..."
    foreach ($proc in $running) {
        try {
            if ($proc.MainWindowHandle -ne [IntPtr]::Zero) {
                $null = $proc.CloseMainWindow()
            }
        } catch {}
    }

    $deadline = (Get-Date).AddSeconds(3)
    while ((Get-Date) -lt $deadline) {
        $stillAlive = @($running | Where-Object { -not $_.HasExited })
        if ($stillAlive.Count -eq 0) {
            break
        }
        Start-Sleep -Milliseconds 150
    }

    foreach ($proc in $running) {
        if (-not $proc.HasExited) {
            try {
                Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
            } catch {}
        }
    }
    Start-Sleep -Milliseconds 300
}

function Notify-ShellAssociationsChanged {
    if (-not ('BraveRust.ShellNotify' -as [type])) {
        Add-Type -Namespace 'BraveRust' -Name 'ShellNotify' -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("shell32.dll", CharSet = System.Runtime.InteropServices.CharSet.Auto, SetLastError = true)]
public static extern void SHChangeNotify(uint wEventId, uint uFlags, System.IntPtr dwItem1, System.IntPtr dwItem2);
'@
    }
    [BraveRust.ShellNotify]::SHChangeNotify(0x08000000, 0x0000, [System.IntPtr]::Zero, [System.IntPtr]::Zero)
}

$installDir = Join-Path $env:LOCALAPPDATA 'BraveRust'
$targetExe = Join-Path $installDir 'brave-rust.exe'
$dataDir = Join-Path $env:LOCALAPPDATA 'brave-rust'
$startMenuDir = [Environment]::GetFolderPath('Programs')
$shortcutPath = Join-Path $startMenuDir 'Brave Rust.lnk'

# 1. Stop running installed copy if any
Stop-InstalledInstance -InstalledExePath $targetExe

# 2. Remove HKCU default browser registration
$regAppsPath = 'HKCU:\Software\RegisteredApplications'
if (Test-Path -LiteralPath $regAppsPath) {
    $prop = Get-ItemProperty -LiteralPath $regAppsPath -Name 'Brave Rust' -ErrorAction SilentlyContinue
    if ($null -ne $prop) {
        Remove-ItemProperty -LiteralPath $regAppsPath -Name 'Brave Rust' -Force
    }
}

foreach ($regKey in @(
    'HKCU:\Software\Clients\StartMenuInternet\BraveRust',
    'HKCU:\Software\Classes\BraveRustHTML'
)) {
    if (Test-Path -LiteralPath $regKey) {
        Remove-Item -LiteralPath $regKey -Recurse -Force
    }
}

# 3. Remove Start Menu shortcut
if (Test-Path -LiteralPath $shortcutPath) {
    Remove-Item -LiteralPath $shortcutPath -Force
}

# 4. Remove installed binary (and install directory if now empty)
if (Test-Path -LiteralPath $targetExe) {
    Remove-Item -LiteralPath $targetExe -Force
}
if (Test-Path -LiteralPath $installDir) {
    $remaining = @(Get-ChildItem -LiteralPath $installDir -Force -ErrorAction SilentlyContinue)
    if ($remaining.Count -eq 0) {
        Remove-Item -LiteralPath $installDir -Force
    }
}

# 5. Optionally remove user profile data
if ($RemoveData) {
    if (Test-Path -LiteralPath $dataDir) {
        Remove-Item -LiteralPath $dataDir -Recurse -Force
        Write-Host "Removed user profile data: $dataDir" -ForegroundColor Yellow
    }
} else {
    Write-Host "Preserved user profile data: $dataDir (pass -RemoveData to delete it)"
}

# 6. Notify Windows Shell
Notify-ShellAssociationsChanged

Write-Host "Brave Rust default browser registration and binary uninstalled." -ForegroundColor Green
