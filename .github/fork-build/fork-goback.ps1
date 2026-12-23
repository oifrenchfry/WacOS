# Restores the WacOS that was installed before INSTALL.cmd.
$ErrorActionPreference = 'Stop'
$dest = Join-Path $env:LOCALAPPDATA 'Programs\WacOS'
$backup = "$dest-before-fork"
function From-Install {
    @(Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith("$dest\", [StringComparison]::OrdinalIgnoreCase) })
}
try {
    if (-not (Test-Path "$backup\bin\WacOSShell.exe")) { throw "There is no backup in $backup. Nothing was changed." }
    $background = 'WacOSShell', 'WacOSFinder', 'WacOSScreenshot', 'WacOSTitleBars', 'WacOSWindow32Host'
    $open = @(From-Install | Where-Object { $_.ProcessName -notin $background -and $_.MainWindowHandle -ne 0 })
    if ($open) { throw "Save your work and close these first: $(($open.ProcessName | Sort-Object -Unique) -join ', ')" }

    $wasRunning = [bool](Get-Process WacOSShell -ErrorAction SilentlyContinue)
    foreach ($exe in 'WacOSShell', 'WacOSTitleBars') {
        if (Get-Process $exe -ErrorAction SilentlyContinue) { Start-Process "$dest\bin\$exe.exe" -ArgumentList '--sair' -Wait }
    }
    for ($i = 0; $i -lt 40 -and (Get-Process WacOSShell -ErrorAction SilentlyContinue); $i++) { Start-Sleep -Milliseconds 500 }
    if (Get-Process WacOSShell -ErrorAction SilentlyContinue) { throw 'WacOS did not close. Press Ctrl+Alt+Shift+F12, then run GO-BACK.cmd again.' }
    for ($i = 0; $i -lt 40; $i++) {
        $windows = @(From-Install | Where-Object { $_.ProcessName -in $background -and $_.MainWindowHandle -ne 0 })
        if (-not $windows) { break }
        if ($i % 4 -eq 0) { foreach ($p in $windows) { [void]$p.CloseMainWindow() } }
        Start-Sleep -Milliseconds 500
    }
    From-Install | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Seconds 2

    # a file still loaded by another program cannot be overwritten, but it can be renamed out of the way
    foreach ($f in @(Get-ChildItem $dest -Recurse -File | Where-Object { $_.Extension -ne '.log' -and $_.Name -notlike '*.em-uso-*' })) {
        try { [IO.File]::Open($f.FullName, 'Open', 'ReadWrite', 'None').Close() }
        catch { try { Rename-Item -LiteralPath $f.FullName ($f.Name + '.em-uso-' + [guid]::NewGuid().ToString('N').Substring(0, 8)) } catch { } }
    }

    robocopy $backup $dest /MIR /R:3 /W:2 /XF *.log *.em-uso-* /NFL /NDL /NJH /NJS /NP | Out-Null
    if ($LASTEXITCODE -ge 8) { throw 'Some files are still in use. Sign out of Windows, sign in, and run GO-BACK.cmd again.' }
    if ($wasRunning) { Start-Process "$dest\bin\WacOSShell.exe" -WorkingDirectory "$dest\bin" }
    Write-Host "`nDone. You are back on the version you had." -ForegroundColor Green
} catch {
    Write-Host "`n$_" -ForegroundColor Red
    exit 1
}
