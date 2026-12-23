# TEMPORÁRIO (sai antes do PR): abre os apps novos no runner, mexe neles e fotografa
$ErrorActionPreference = 'Continue'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class U {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int dx, int dy, int d, IntPtr e);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int ht, uint f);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
}
'@
[U]::SetProcessDPIAware() | Out-Null
$bin = "$PWD\target\release"
$fotos = "$PWD\fotos"; New-Item -ItemType Directory -Force $fotos | Out-Null
$dados = "$env:TEMP\wacos-teste"; Remove-Item $dados -Recurse -Force -ErrorAction SilentlyContinue; New-Item -ItemType Directory -Force $dados | Out-Null
function Nota($t) { Write-Output "::notice::$t" }
function Abrir($exe, $argumentos) {
  $p = if ($argumentos) { Start-Process "$bin\$exe.exe" -ArgumentList $argumentos -PassThru } else { Start-Process "$bin\$exe.exe" -PassThru }
  foreach ($i in 1..40) { Start-Sleep -Milliseconds 500; $p.Refresh(); if ($p.HasExited -or $p.MainWindowHandle -ne 0) { break } }
  Start-Sleep -Seconds 2
  $p.Refresh()
  if ($p.HasExited) { Write-Output "::error::$exe saiu sozinho com $($p.ExitCode)" }
  return $p
}
function Frente($p) { $p.Refresh(); [U]::SetWindowPos($p.MainWindowHandle, [IntPtr]::Zero, 10, 10, 0, 0, 0x0001) | Out-Null; [U]::SetForegroundWindow($p.MainWindowHandle) | Out-Null; Start-Sleep -Milliseconds 700 }
function Cliente($p) { $r = New-Object U+RECT; [U]::GetClientRect($p.MainWindowHandle, [ref]$r) | Out-Null; return $r }
function Clicar($p, $x, $y, $botao = 'esq') {
  $o = New-Object U+POINT; [U]::ClientToScreen($p.MainWindowHandle, [ref]$o) | Out-Null
  [U]::SetCursorPos($o.X + [int]$x, $o.Y + [int]$y) | Out-Null; Start-Sleep -Milliseconds 250
  $d, $u = if ($botao -eq 'dir') { 8, 16 } else { 2, 4 }
  [U]::mouse_event($d, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 60; [U]::mouse_event($u, 0, 0, 0, [IntPtr]::Zero)
  Start-Sleep -Milliseconds 700
}
function Teclas($t, $ms = 900) { [System.Windows.Forms.SendKeys]::SendWait($t); Start-Sleep -Milliseconds $ms }
function Foto($nome, $p = $null, $margem = 0) {
  $s = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $x = 0; $y = 0; $w = $s.Width; $h = $s.Height
  if ($p) { $p.Refresh(); $r = New-Object U+RECT; [U]::GetWindowRect($p.MainWindowHandle, [ref]$r) | Out-Null
    $x = [Math]::Max(0, $r.L - $margem); $y = [Math]::Max(0, $r.T - $margem); $w = [Math]::Min($s.Width - $x, $r.R - $r.L + 2*$margem); $h = [Math]::Min($s.Height - $y, $r.B - $r.T + 2*$margem) }
  $b = New-Object Drawing.Bitmap $w, $h; $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen($x, $y, 0, 0, $b.Size); $g.Dispose()
  $enc = [Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | Where-Object MimeType -eq 'image/jpeg'
  $par = New-Object Drawing.Imaging.EncoderParameters 1; $par.Param[0] = New-Object Drawing.Imaging.EncoderParameter ([Drawing.Imaging.Encoder]::Quality), ([long]62)
  $b.Save("$fotos\$nome.jpg", $enc, $par); $b.Dispose()
}
function Fechar($p) { if (-not $p.HasExited) { $p.CloseMainWindow() | Out-Null; Start-Sleep -Seconds 2; $p.Refresh() }; if (-not $p.HasExited) { Write-Output "::warning::$($p.ProcessName) não fechou"; $p.Kill() } }

# ---- Stickies: criar, sair, reabrir
$st = "$dados\adesivos"
$p = Abrir 'WacOSStickies' @('--dados', $st)
Teclas '^n' 1500; Teclas 'Groceries{ENTER}Milk, eggs and coffee'; Teclas '^2' 800; Teclas '^q' 2500
$p = Abrir 'WacOSStickies' @('--dados', $st); Start-Sleep 2
$b = New-Object Drawing.Bitmap 520, 420; $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(0, 0, 0, 0, $b.Size); $g.Dispose(); $b.Save("$fotos\02-stickies-reaberto.jpg", [Drawing.Imaging.ImageFormat]::Jpeg); $b.Dispose()
Teclas '^q' 2000; if (-not $p.HasExited) { $p.Kill() }

# ---- Dictionary
$p = Abrir 'WacOSDictionary' 'apple'; Frente $p; Start-Sleep 8; Foto '03-dictionary' $p; Fechar $p

# ---- Font Book: instalar, remover, fechar, reabrir
$arq = "$env:LOCALAPPDATA\Microsoft\Windows\Fonts\ChicagoFLF.ttf"
$fonte = (Resolve-Path "$PWD\..\icones\system1\ChicagoFLF.ttf").Path
$p = Abrir 'WacOSFontBook' "`"$fonte`""; Teclas '{ENTER}' 3000; Frente $p
Clicar $p 280 110
Clicar $p (190 + 12 + 164 + 16) 26; Teclas '{ENTER}' 3000; Foto '10-fontbook-removida' $p
Nota "logo depois de remover: arquivo=$(Test-Path $arq) pendentes=$((Get-Content "$env:APPDATA\Shell\fontes-a-apagar.txt" -ErrorAction SilentlyContinue) -join ',')"
Fechar $p
$p = Abrir 'WacOSFontBook' $null; Start-Sleep 2
Nota "depois de reabrir: arquivo=$(Test-Path $arq) pendentes=$((Get-Content "$env:APPDATA\Shell\fontes-a-apagar.txt" -ErrorAction SilentlyContinue) -join ',')"
Fechar $p

# ---- Voice Memos: o aviso do microfone fecha com Esc?
$gr = "$dados\gravacoes"; New-Item -ItemType Directory -Force $gr | Out-Null
$p = Abrir 'WacOSVoiceMemos' @('--dados', $gr); Frente $p; $c = Cliente $p
Clicar $p 140 ($c.B - 42); Start-Sleep 2
Teclas '{ESC}' 2000; Foto '14-voicememos-depois-do-esc'
Fechar $p

# ---- Stocks
Remove-Item "$env:APPDATA\Shell\bolsa.txt" -ErrorAction SilentlyContinue
$p = Abrir 'WacOSStocks' $null; Frente $p; Start-Sleep 14; Foto '15-stocks' $p; Fechar $p
Get-ChildItem $fotos | ForEach-Object { Nota "$($_.Name) $($_.Length)" }
