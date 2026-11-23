# Builds dist\MarkII-Setup-v<versão>.exe: a single installer made with IExpress,
# which ships with Windows (nothing to download). It runs scripts\package.ps1
# first (unless -SkipBuild) and wraps its windows-x64 folder.
#   powershell -ExecutionPolicy Bypass -File scripts\make-installer.ps1
param([switch]$SkipBuild)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

if (-not $SkipBuild) {
    & "$PSScriptRoot\package.ps1"
    if (-not $?) { throw "package.ps1 failed" }
}
$ver = (Select-String -Path "crates\markii-gpui\Cargo.toml" -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$app = "dist\v$ver\windows-x64"
if (-not (Test-Path "$app\MarkII.exe")) { throw "$app\MarkII.exe not found (run without -SkipBuild)" }

$stage = Join-Path $root "target\installer"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage | Out-Null

# the app goes in as one zip: IExpress only keeps a flat list of files
Write-Host "== app.zip"
& "$env:SystemRoot\System32\tar.exe" -a -cf "$stage\app.zip" -C $app *
if ($LASTEXITCODE) { throw "tar failed" }
# Windows PowerShell 5.1 needs the BOM to read the accents in the scripts
$utf8Bom = New-Object System.Text.UTF8Encoding($true)
foreach ($f in "install.ps1", "uninstall.ps1") {
    [IO.File]::WriteAllText("$stage\$f", [IO.File]::ReadAllText("$PSScriptRoot\installer\$f"), $utf8Bom)
}
[IO.File]::WriteAllText("$stage\version.txt", $ver)

$out = Join-Path $root "dist\MarkII-Setup-v$ver.exe"
if (Test-Path $out) { Remove-Item -Force $out }
$files = "app.zip", "install.ps1", "uninstall.ps1", "version.txt"
$sed = @"
[Version]
Class=IEXPRESS
SEDVersion=3
[Options]
PackagePurpose=InstallApp
ShowInstallProgramWindow=1
HideExtractAnimation=0
UseLongFileName=1
InsideCompressed=0
CAB_FixedSize=0
CAB_ResvCodeSigning=0
RebootMode=N
InstallPrompt=%InstallPrompt%
DisplayLicense=%DisplayLicense%
FinishMessage=%FinishMessage%
TargetName=%TargetName%
FriendlyName=%FriendlyName%
AppLaunched=%AppLaunched%
PostInstallCmd=%PostInstallCmd%
AdminQuietInstCmd=%AdminQuietInstCmd%
UserQuietInstCmd=%UserQuietInstCmd%
SourceFiles=SourceFiles
[Strings]
InstallPrompt=
DisplayLicense=
FinishMessage=
TargetName=$out
FriendlyName=Mark II v$ver
AppLaunched=powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File install.ps1
PostInstallCmd=<None>
AdminQuietInstCmd=
UserQuietInstCmd=
$(($files | ForEach-Object -Begin { $i = 0 } -Process { "FILE$i=`"$_`""; $i++ }) -join "`r`n")
[SourceFiles]
SourceFiles0=$stage\
[SourceFiles0]
$(($files | ForEach-Object -Begin { $i = 0 } -Process { "%FILE$i%="; $i++ }) -join "`r`n")
"@
[IO.File]::WriteAllText("$stage\markii.sed", ($sed -replace "`r?`n", "`r`n"), [Text.Encoding]::Default)

Write-Host "== IExpress"
# the 32-bit IExpress: the 64-bit one exits with 1 and builds nothing on some Windows builds
$ixp = "$env:SystemRoot\SysWOW64\iexpress.exe"
if (-not (Test-Path $ixp)) { $ixp = "$env:SystemRoot\System32\iexpress.exe" }
$p = Start-Process $ixp -ArgumentList "/N", "/Q", "$stage\markii.sed" -Wait -PassThru
if (-not (Test-Path $out)) { throw "IExpress did not create $out (exit $($p.ExitCode))" }
$mb = [math]::Round((Get-Item $out).Length / 1MB, 1)
Write-Host "OK $out ($mb MB)"
