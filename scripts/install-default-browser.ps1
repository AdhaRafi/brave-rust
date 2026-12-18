<#
.SYNOPSIS
    Installs Brave Rust for the current user (no Admin required) and registers it
    as an available default web browser in Windows 10/11.

.PARAMETER SourceExe
    Optional path to brave-rust.exe. Defaults to target\release\brave-rust.exe
    (or .\brave-rust.exe next to the script for extracted release packages).

.PARAMETER NoOpenSettings
    Skip automatically opening Windows Settings -> Default Apps after registration.
#>
[CmdletBinding()]
param(
    [string]$SourceExe,
    [switch]$NoOpenSettings
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Resolve-SourceBinary {
    param([string]$ExplicitPath)

    if ($ExplicitPath) {
        if (-not (Test-Path -LiteralPath $ExplicitPath -PathType Leaf)) {
            throw "Specified SourceExe not found: $ExplicitPath"
        }
        return (Resolve-Path -LiteralPath $ExplicitPath).Path
    }

    $repoRoot = Split-Path -Parent $PSScriptRoot
    $candidates = @(
        (Join-Path $repoRoot 'target\release\brave-rust.exe'),
        (Join-Path $repoRoot 'brave-rust.exe'),
        (Join-Path $PSScriptRoot 'brave-rust.exe')
    )

    foreach ($candidate in $candidates) {
        if (Test-Path -LiteralPath $candidate -PathType Leaf) {
            return (Resolve-Path -LiteralPath $candidate).Path
        }
    }

    throw "Could not find brave-rust.exe. Build it first with 'cargo build --release' or pass -SourceExe <path>."
}

function Stop-InstalledInstance {
    param([string]$InstalledExePath)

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

function Set-RegistryString {
    param(
        [Parameter(Mandatory)][string]$Path,
        [Parameter(Mandatory)][string]$Name,
        [Parameter(Mandatory)][string]$Value
    )

    if (-not (Test-Path -LiteralPath $Path)) {
        New-Item -Path $Path -Force | Out-Null
    }
    if ($Name -eq '(Default)') {
        Set-Item -LiteralPath $Path -Value $Value
    } else {
        New-ItemProperty -LiteralPath $Path -Name $Name -Value $Value -PropertyType String -Force | Out-Null
    }
}

function Notify-ShellAssociationsChanged {
    if (-not ('BraveRust.ShellNotify' -as [type])) {
        Add-Type -Namespace 'BraveRust' -Name 'ShellNotify' -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("shell32.dll", CharSet = System.Runtime.InteropServices.CharSet.Auto, SetLastError = true)]
public static extern void SHChangeNotify(uint wEventId, uint uFlags, System.IntPtr dwItem1, System.IntPtr dwItem2);
'@
    }
    # SHCNE_ASSOCCHANGED = 0x08000000, SHCNF_IDLIST = 0x0000
    [BraveRust.ShellNotify]::SHChangeNotify(0x08000000, 0x0000, [System.IntPtr]::Zero, [System.IntPtr]::Zero)
}

$resolvedSource = Resolve-SourceBinary -ExplicitPath $SourceExe

$installDir = Join-Path $env:LOCALAPPDATA 'BraveRust'
$targetExe = Join-Path $installDir 'brave-rust.exe'
$startMenuDir = [Environment]::GetFolderPath('Programs')
$shortcutPath = Join-Path $startMenuDir 'Brave Rust.lnk'

# 1. Copy executable to %LOCALAPPDATA%\BraveRust\brave-rust.exe
Stop-InstalledInstance -InstalledExePath $targetExe
New-Item -ItemType Directory -Path $installDir -Force | Out-Null
if ([System.IO.Path]::GetFullPath($resolvedSource) -ine [System.IO.Path]::GetFullPath($targetExe)) {
    Copy-Item -LiteralPath $resolvedSource -Destination $targetExe -Force
}

# 2. Create Start Menu shortcut
$wshell = New-Object -ComObject WScript.Shell
$shortcut = $wshell.CreateShortcut($shortcutPath)
$shortcut.TargetPath = $targetExe
$shortcut.WorkingDirectory = $installDir
$shortcut.IconLocation = "$targetExe,0"
$shortcut.Description = 'Lightweight Brave-inspired desktop browser written in Rust'
$shortcut.Save()

# 3. Register ProgID & StartMenuInternet client in per-user HKCU (no Admin required)
$progIdKey = 'HKCU:\Software\Classes\BraveRustHTML'
Set-RegistryString -Path $progIdKey -Name '(Default)' -Value 'Brave Rust HTML Document'
Set-RegistryString -Path "$progIdKey\DefaultIcon" -Name '(Default)' -Value "$targetExe,0"
Set-RegistryString -Path "$progIdKey\shell\open\command" -Name '(Default)' -Value "`"$targetExe`" `"%1`""
Set-RegistryString -Path "$progIdKey\Application" -Name 'ApplicationName' -Value 'Brave Rust'
Set-RegistryString -Path "$progIdKey\Application" -Name 'ApplicationIcon' -Value "$targetExe,0"
Set-RegistryString -Path "$progIdKey\Application" -Name 'ApplicationDescription' -Value 'Lightweight, bloat-free Brave-inspired desktop browser written in Rust'

$clientKey = 'HKCU:\Software\Clients\StartMenuInternet\BraveRust'
Set-RegistryString -Path $clientKey -Name '(Default)' -Value 'Brave Rust'
Set-RegistryString -Path "$clientKey\DefaultIcon" -Name '(Default)' -Value "$targetExe,0"
Set-RegistryString -Path "$clientKey\shell\open\command" -Name '(Default)' -Value "`"$targetExe`""

$capKey = "$clientKey\Capabilities"
Set-RegistryString -Path $capKey -Name 'ApplicationName' -Value 'Brave Rust'
Set-RegistryString -Path $capKey -Name 'ApplicationDescription' -Value 'Lightweight, bloat-free Brave-inspired desktop browser written in Rust'
Set-RegistryString -Path $capKey -Name 'ApplicationIcon' -Value "$targetExe,0"

Set-RegistryString -Path "$capKey\URLAssociations" -Name 'http' -Value 'BraveRustHTML'
Set-RegistryString -Path "$capKey\URLAssociations" -Name 'https' -Value 'BraveRustHTML'

Set-RegistryString -Path "$capKey\FileAssociations" -Name '.htm' -Value 'BraveRustHTML'
Set-RegistryString -Path "$capKey\FileAssociations" -Name '.html' -Value 'BraveRustHTML'

Set-RegistryString -Path 'HKCU:\Software\RegisteredApplications' -Name 'Brave Rust' -Value 'Software\Clients\StartMenuInternet\BraveRust\Capabilities'

# 4. Notify Windows Shell that file/URL associations changed
Notify-ShellAssociationsChanged

Write-Host ""
Write-Host "Brave Rust installed and registered successfully!" -ForegroundColor Green
Write-Host "  Executable : $targetExe"
Write-Host "  Start Menu : $shortcutPath"
Write-Host "  Registry   : HKCU\Software\Clients\StartMenuInternet\BraveRust"
Write-Host ""

if (-not $NoOpenSettings) {
    Write-Host "Opening Windows Settings -> Default Apps..." -ForegroundColor Cyan
    Write-Host "Select 'Brave Rust' and click 'Set default' to make it your default browser."
    Start-Process 'ms-settings:defaultapps'
}
