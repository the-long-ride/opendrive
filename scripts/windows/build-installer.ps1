[CmdletBinding()]
param(
    [ValidatePattern('^v[0-9]+\.[0-9]+\.[0-9]+[0-9A-Za-z.-]*$')]
    [string]$Tag,
    [ValidatePattern('^[0-9]+\.[0-9]+\.[0-9]+$')]
    [string]$Version,
    [string]$Nsis,
    [switch]$VerifyUpgrade
)

$ErrorActionPreference = 'Stop'
if (!$IsWindows) { throw 'Run this command in PowerShell 7 on Windows.' }
$repo = (Resolve-Path "$PSScriptRoot/../..").Path
Push-Location $repo
try {
    if (!$Nsis) {
        $fromPath = Get-Command makensis.exe -ErrorAction SilentlyContinue
        $Nsis = if ($fromPath) { $fromPath.Source } else { "${env:ProgramFiles(x86)}\NSIS\makensis.exe" }
    }
    if (!(Test-Path -LiteralPath $Nsis -PathType Leaf)) { throw 'NSIS is required. Install it or pass -Nsis with the path to makensis.exe.' }
    $Nsis = (Resolve-Path -LiteralPath $Nsis).Path
    $manifest = Get-Content Cargo.toml -Raw
    $workspace = [regex]::Match($manifest, '(?ms)^\[workspace\.package\]\s*(?<body>.*?)(?=^\[|\z)').Groups['body'].Value
    $workspaceVersion = [regex]::Match($workspace, '(?m)^version\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+)"\s*$').Groups[1].Value
    if (!$workspaceVersion -or ($Version -and $Version -ne $workspaceVersion)) { throw 'Release version does not match the workspace version.' }
    $Version = $workspaceVersion
    if (!$Tag) { $Tag = "v$Version" }

    $head = git rev-parse --verify HEAD
    if ($LASTEXITCODE -ne 0) { throw 'Unable to resolve the source commit.' }
    $branch = git rev-parse --abbrev-ref HEAD
    if ($LASTEXITCODE -ne 0) { throw 'Unable to resolve the source branch.' }
    $changes = @(git status --porcelain=v1 -- . ':(exclude)dist')
    if ($LASTEXITCODE -ne 0) { throw 'Unable to inspect the source worktree.' }
    $dirty = $changes.Count -gt 0

    $cargoDir = 'target/windows-installer'
    cargo build -p opendrive-app --release --locked --target x86_64-pc-windows-msvc --target-dir $cargoDir
    if ($LASTEXITCODE -ne 0) { throw 'Windows release build failed.' }
    $binary = (Resolve-Path "$cargoDir/x86_64-pc-windows-msvc/release/opendrive.exe").Path

    if ((git rev-parse --verify HEAD) -ne $head -or $LASTEXITCODE -ne 0) { throw 'The source commit changed during the build.' }
    New-Item -ItemType Directory -Force -Path dist | Out-Null
    $dist = (Resolve-Path dist).Path
    $filePrefix = "opendrive-$Tag-windows-x86_64"
    $stage = New-Item -ItemType Directory -Path (Join-Path $cargoDir ([guid]::NewGuid().ToString('N')))
    try {
        $setup = Join-Path $stage.FullName "$filePrefix-setup.exe"
        & $Nsis /NOCD "/DVERSION=$Version" "/DAPP_BINARY=$binary" "/DOUTPUT_PATH=$setup" scripts/windows/installer.nsi
        if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $setup -PathType Leaf)) { throw 'NSIS installer compilation failed.' }
        if ($VerifyUpgrade) {
            & "$PSScriptRoot/test-installer-upgrade.ps1" -Nsis $Nsis -Version $Version -Binary $binary -Directory $stage.FullName
        }
        $portable = New-Item -ItemType Directory -Path (Join-Path $stage.FullName 'portable')
        Copy-Item $binary -Destination $portable.FullName
        Copy-Item README.md, PRIVACY.md -Destination $portable.FullName
        Copy-Item crates/opendrive-app/assets/fonts/OFL.txt -Destination (Join-Path $portable.FullName 'NotoSansCJK-OFL.txt')
        Copy-Item crates/opendrive-app/assets/fonts/README.txt -Destination (Join-Path $portable.FullName 'NotoSansCJK-README.txt')
        $zipName = "$filePrefix-portable.zip"
        Compress-Archive -Path "$($portable.FullName)/*" -DestinationPath (Join-Path $stage.FullName $zipName)
        $finalSetup = Join-Path $dist "$filePrefix-setup.exe"
        Copy-Item -LiteralPath $setup -Destination $finalSetup -Force
        Copy-Item -LiteralPath (Join-Path $stage.FullName $zipName) -Destination $dist -Force
        Write-Output "Source $branch $head (working-tree edits: $dirty)"
        Write-Output "Setup $finalSetup"
        Write-Output "SHA256 $((Get-FileHash -LiteralPath $finalSetup).Hash)"
    } finally {
        $resolvedStage = (Resolve-Path -LiteralPath $stage.FullName).Path
        $stageParent = (Resolve-Path -LiteralPath $cargoDir).Path
        if ((Split-Path -Parent $resolvedStage) -ne $stageParent) { throw 'Unexpected installer staging directory.' }
        Remove-Item -LiteralPath $resolvedStage -Recurse -Force
    }
} finally { Pop-Location }
