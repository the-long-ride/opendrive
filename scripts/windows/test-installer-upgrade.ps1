[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Nsis,
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$Binary,
    [Parameter(Mandatory)][string]$Directory
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath $Directory).Path
$id = [guid]::NewGuid().ToString('N')
$key = "Software\OpenDriveInstallerTests\$id"
$setup = Join-Path $root 'upgrade-fixture.exe'
$install = Join-Path $root 'install path'
$portable = Join-Path $root 'portable fixture'
$menu = Join-Path $root 'menu fixture'
$desktop = Join-Path $root 'desktop fixture'
New-Item -ItemType Directory -Path $install, $portable, $menu, $desktop | Out-Null
$installedExe = Join-Path $install 'opendrive.exe'
$portableExe = Join-Path $portable 'opendrive.exe'
$shell = Join-Path $env:WINDIR 'System32\WindowsPowerShell\v1.0\powershell.exe'
Copy-Item -LiteralPath $shell -Destination $installedExe
Copy-Item -LiteralPath $shell -Destination $portableExe

& $Nsis /NOCD "/DVERSION=$Version" "/DAPP_BINARY=$Binary" "/DOUTPUT_PATH=$setup" "/DRUN_KEY=$key\Run" "/DUNINSTALL_KEY=$key\Uninstall" "/DMENU_ROOT=$menu" "/DDESKTOP_ROOT=$desktop" scripts/windows/installer.nsi
if ($LASTEXITCODE -ne 0) { throw 'Unable to compile isolated upgrade fixture.' }

$processes = @()
try {
    $sleepArgs = '-NoLogo -NoProfile -NonInteractive -Command "Start-Sleep -Seconds 90"'
    $installed = Start-Process -FilePath $installedExe -ArgumentList $sleepArgs -WindowStyle Hidden -PassThru
    $processes += $installed
    $separate = Start-Process -FilePath $portableExe -ArgumentList $sleepArgs -WindowStyle Hidden -PassThru
    $processes += $separate
    Start-Sleep -Milliseconds 300
    if ($installed.HasExited -or $separate.HasExited) { throw 'A fixture process exited before the upgrade.' }
    $upgrade = Start-Process -FilePath $setup -ArgumentList "/S /D=$install" -WindowStyle Hidden -PassThru
    $processes += $upgrade
    if (!$upgrade.WaitForExit(30000) -or $upgrade.ExitCode -ne 0) { throw 'Silent upgrade fixture failed.' }
    if (!$installed.HasExited -or $separate.HasExited) { throw 'Upgrade did not stop only the installed process.' }
    if ((Get-FileHash -LiteralPath $installedExe).Hash -ne (Get-FileHash -LiteralPath $Binary).Hash) { throw 'Upgraded executable differs from the release binary.' }
    $entry = Get-ItemProperty -LiteralPath "HKCU:\$key\Uninstall"
    if ($entry.InstallLocation -ne $install -or $entry.DisplayVersion -ne $Version -or $entry.EstimatedSize -le 0 -or
        !(Test-Path -LiteralPath (Join-Path $install 'Uninstall.exe') -PathType Leaf)) {
        throw 'Upgrade did not register the installed payload.'
    }
    Write-Output 'Isolated upgrade verified executable replacement, portable process survival, and Installed Apps registration.'
} finally {
    foreach ($process in $processes) {
        if (!$process.HasExited) { $process.Kill(); $process.WaitForExit() }
        $process.Dispose()
    }
    [Microsoft.Win32.Registry]::CurrentUser.DeleteSubKeyTree($key, $false)
}
