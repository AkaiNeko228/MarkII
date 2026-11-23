# Mark II installer (runs from the IExpress Setup.exe, in the temp folder it extracts to).
# Per-user install, no administrator needed: %LOCALAPPDATA%\Programs\MarkII,
# shortcuts in the Start menu and on the desktop, and an entry in
# "Aplicativos instalados" that runs uninstall.ps1. Settings in
# %APPDATA%\com.akaineko.markii are never touched.
$ErrorActionPreference = "Stop"
# the Setup.exe stub is 32-bit (64-bit IExpress fails on some Windows builds); go on in 64-bit PowerShell
if (-not [Environment]::Is64BitProcess -and [Environment]::Is64BitOperatingSystem) {
    & "$env:windir\Sysnative\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -ExecutionPolicy Bypass -File $PSCommandPath
    exit $LASTEXITCODE
}
Add-Type -AssemblyName System.Windows.Forms
$title = "Mark II"
$src = $PSScriptRoot
$ver = (Get-Content "$src\version.txt" -Raw).Trim()
$dest = Join-Path $env:LOCALAPPDATA "Programs\MarkII"
$exe = Join-Path $dest "MarkII.exe"

function Ask($text, $buttons = "OKCancel", $icon = "Information") {
    [System.Windows.Forms.MessageBox]::Show($text, $title, $buttons, $icon)
}

try {
    $old = if (Test-Path $exe) { " (substitui a versão já instalada)" } else { "" }
    if ((Ask "Instalar o Mark II v$ver em:`n$dest$old`n`nSuas configurações são mantidas.") -ne "OK") { exit 1 }

    # close a running Mark II from this folder (and its sensors helper) so the files can be replaced
    $running = Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith($dest, [StringComparison]::OrdinalIgnoreCase) }
    if ($running) {
        if ((Ask "O Mark II está aberto. Fechar para atualizar?" "OKCancel" "Question") -ne "OK") { exit 1 }
        $running | ForEach-Object { try { $_.CloseMainWindow() | Out-Null } catch {} }
        Start-Sleep -Seconds 3
        Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith($dest, [StringComparison]::OrdinalIgnoreCase) } | Stop-Process -Force -ErrorAction SilentlyContinue
        Start-Sleep -Seconds 1
    }

    New-Item -ItemType Directory -Force $dest | Out-Null
    # tar ships with Windows 10+ and is much faster than Expand-Archive
    & "$env:SystemRoot\System32\tar.exe" -xf "$src\app.zip" -C $dest
    if ($LASTEXITCODE) { throw "não deu para copiar os arquivos (algum ainda está em uso?)" }
    Copy-Item "$src\uninstall.ps1" $dest -Force
    if (-not (Test-Path $exe)) { throw "MarkII.exe não ficou na pasta de instalação" }

    $sh = New-Object -ComObject WScript.Shell
    foreach ($lnk in @(
        (Join-Path ([Environment]::GetFolderPath("Programs")) "Mark II.lnk"),
        (Join-Path ([Environment]::GetFolderPath("Desktop")) "Mark II.lnk"))) {
        $s = $sh.CreateShortcut($lnk)
        $s.TargetPath = $exe
        $s.WorkingDirectory = $dest
        $s.IconLocation = "$exe,0"
        $s.Description = "Mark II - monitor do PC"
        $s.Save()
    }

    $key = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\MarkII"
    New-Item -Force $key | Out-Null
    $kb = [int]((Get-ChildItem $dest -Recurse -File | Measure-Object Length -Sum).Sum / 1KB)
    $props = @{
        DisplayName     = "Mark II"
        DisplayVersion  = $ver
        Publisher       = "AkaiNeko"
        DisplayIcon     = "$exe,0"
        InstallLocation = $dest
        UninstallString = "powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$dest\uninstall.ps1`""
    }
    foreach ($k in $props.Keys) { Set-ItemProperty $key $k $props[$k] }
    foreach ($k in "NoModify", "NoRepair") { New-ItemProperty $key $k -Value 1 -PropertyType DWord -Force | Out-Null }
    New-ItemProperty $key EstimatedSize -Value $kb -PropertyType DWord -Force | Out-Null

    if ((Ask "Mark II v$ver instalado.`n`nAbrir agora?" "YesNo" "Information") -eq "Yes") {
        Start-Process $exe -WorkingDirectory $dest
    }
} catch {
    Ask "A instalação falhou:`n$($_.Exception.Message)" "OK" "Error" | Out-Null
    exit 1
}
