# Puts this build over the WacOS already installed on this PC, after copying the current one aside.
# The work itself is done by the repository's own updater step: instalar.ps1 -Atualizar (programs and icons only).
$ErrorActionPreference = 'Stop'
$dest = Join-Path $env:LOCALAPPDATA 'Programs\WacOS'
$backup = "$dest-before-fork"
function Copy-Tree($from, $to) {
    robocopy $from $to /E /R:2 /W:1 /XF *.log *.em-uso-* /NFL /NDL /NJH /NJS /NP | Out-Null
    if ($LASTEXITCODE -ge 8) { throw "Could not copy $from to $to. Nothing was installed." }
}
try {
    if (-not (Test-Path "$dest\bin\WacOSShell.exe")) { throw "WacOS was not found in $dest. Nothing was changed." }
    $other = @(Get-Process WacOSShell -ErrorAction SilentlyContinue | Where-Object { $_.Path -and -not $_.Path.StartsWith("$dest\", [StringComparison]::OrdinalIgnoreCase) })
    if ($other) { throw "WacOS is running from $($other[0].Path), not from $dest. Nothing was changed." }

    $now = "$(Get-Content "$dest\bin\versao.txt" -TotalCount 1 -ErrorAction SilentlyContinue)"
    if ($now.StartsWith('fork-') -and (Test-Path "$backup\bin\WacOSShell.exe")) {
        Write-Host "Keeping the backup already in $backup"
    } else {
        Write-Host "Copying your current WacOS to $backup ..."
        if (Test-Path "$backup.partial") { Remove-Item "$backup.partial" -Recurse -Force }
        Copy-Tree $dest "$backup.partial"
        if (Test-Path $backup) { Remove-Item $backup -Recurse -Force }
        Rename-Item "$backup.partial" (Split-Path $backup -Leaf)
        $settings = Join-Path $env:APPDATA 'Shell'
        if (Test-Path $settings) {
            if (Test-Path "$backup-settings") { Remove-Item "$backup-settings" -Recurse -Force }
            Copy-Tree $settings "$backup-settings"
        }
    }

    & powershell -NoProfile -ExecutionPolicy Bypass -File "$PSScriptRoot\instalar.ps1" -Atualizar -Silencioso -FecharFinder
    if ($LASTEXITCODE -ne 0) { throw "The installer stopped (see the message above). If WacOS does not start, run GO-BACK.cmd." }
    Write-Host "`nDone. The test build is installed. To return to the version you had, run GO-BACK.cmd." -ForegroundColor Green
} catch {
    Write-Host "`n$_" -ForegroundColor Red
    exit 1
}
