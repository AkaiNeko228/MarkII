# Mark II uninstaller: run from "Aplicativos instalados" (or by hand). Removes the
# program folder, the shortcuts and the uninstall entry. Settings in
# %APPDATA%\com.akaineko.markii are kept unless the user asks to remove them.
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Windows.Forms
$title = "Mark II"
$dest = $PSScriptRoot
$cfg = Join-Path $env:APPDATA "com.akaineko.markii"

function Ask($text, $buttons, $icon) {
    [System.Windows.Forms.MessageBox]::Show($text, $title, $buttons, $icon)
}

try {
    if ((Ask "Desinstalar o Mark II?`n$dest" "YesNo" "Question") -ne "Yes") { exit 1 }

    $mine = { Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith($dest, [StringComparison]::OrdinalIgnoreCase) } }
    $p = & $mine
    if ($p) {
        $p | ForEach-Object { try { $_.CloseMainWindow() | Out-Null } catch {} }
        Start-Sleep -Seconds 3
        & $mine | Stop-Process -Force -ErrorAction SilentlyContinue
        Start-Sleep -Seconds 1
    }

    $task = schtasks /Query /TN "Mark II RGB" 2>$null
    $hasTask = $LASTEXITCODE -eq 0
    $LASTEXITCODE = 0

    foreach ($lnk in @(
        (Join-Path ([Environment]::GetFolderPath("Programs")) "Mark II.lnk"),
        (Join-Path ([Environment]::GetFolderPath("Desktop")) "Mark II.lnk"))) {
        Remove-Item $lnk -Force -ErrorAction SilentlyContinue
    }
    Remove-Item "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\MarkII" -Recurse -Force -ErrorAction SilentlyContinue

    Set-Location $env:TEMP
    Remove-Item $dest -Recurse -Force -ErrorAction SilentlyContinue
    $left = Test-Path $dest

    if ((Test-Path $cfg) -and (Ask "Apagar também as configurações do Mark II?`n$cfg`n`n(Não = manter, para uma instalação futura)" "YesNo" "Question") -eq "Yes") {
        Remove-Item $cfg -Recurse -Force -ErrorAction SilentlyContinue
    }

    $msg = "Mark II desinstalado."
    if ($left) { $msg += "`n`nAlguns arquivos estavam em uso e ficaram em:`n$dest`nApague a pasta depois de reiniciar." }
    if ($hasTask) { $msg += "`n`nA tarefa `"Mark II RGB`" do Agendador continua lá; ela precisa de administrador para ser apagada (Agendador de Tarefas > Mark II RGB > Excluir)." }
    Ask $msg "OK" "Information" | Out-Null
} catch {
    Ask "A desinstalação falhou:`n$($_.Exception.Message)" "OK" "Error" | Out-Null
    exit 1
}
