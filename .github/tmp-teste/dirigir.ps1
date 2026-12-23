# TEMPORÁRIO (sai antes do PR): abre os seis apps no runner, mexe nas novidades e fotografa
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
$dados = "C:\wacos-teste"; Remove-Item $dados -Recurse -Force -ErrorAction SilentlyContinue; New-Item -ItemType Directory -Force $dados | Out-Null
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
  $par = New-Object Drawing.Imaging.EncoderParameters 1; $par.Param[0] = New-Object Drawing.Imaging.EncoderParameter ([Drawing.Imaging.Encoder]::Quality), ([long]50)
  $b.Save("$fotos\$nome.jpg", $enc, $par); $b.Dispose()
}
function Fechar($p) { if (-not $p.HasExited) { $p.CloseMainWindow() | Out-Null; Start-Sleep -Seconds 2; $p.Refresh() }; if (-not $p.HasExited) { Write-Output "::warning::$($p.ProcessName) não fechou"; $p.Kill() } }
function Dir($p, $x, $y) { Clicar $p $x $y 'dir' }
function Menu($n) { Teclas "{DOWN $n}{ENTER}" 900 }

function Tam($p, $w = 1000, $h = 720) { $p.Refresh(); [U]::SetWindowPos($p.MainWindowHandle, [IntPtr]::Zero, 8, 8, $w, $h, 0) | Out-Null; [U]::SetForegroundWindow($p.MainWindowHandle) | Out-Null; Start-Sleep -Milliseconds 900 }
function Arrastar($p, $pontos) {
  $o = New-Object U+POINT; [U]::ClientToScreen($p.MainWindowHandle, [ref]$o) | Out-Null
  [U]::SetCursorPos($o.X + $pontos[0][0], $o.Y + $pontos[0][1]) | Out-Null; Start-Sleep -Milliseconds 200
  [U]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero)
  for ($i = 1; $i -lt $pontos.Count; $i++) {
    $a = $pontos[$i-1]; $b = $pontos[$i]
    foreach ($k in 1..6) { [U]::SetCursorPos($o.X + [int]($a[0] + ($b[0]-$a[0])*$k/6), $o.Y + [int]($a[1] + ($b[1]-$a[1])*$k/6)) | Out-Null; [U]::mouse_event(1, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 20 }
  }
  [U]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 500
}
$fix = "$PWD\..\.github\tmp-teste"

# ---- Podcasts
Remove-Item "$env:APPDATA\Shell\podcasts.txt" -ErrorAction SilentlyContinue
$p = Abrir 'WacOSPodcasts' $null; Tam $p; Start-Sleep 12
$c = Cliente $p; Nota "podcasts cliente $($c.R)x$($c.B)"
Foto 'p1-inicio' $p
Clicar $p 320 200; Start-Sleep 12
Foto 'p2-programa' $p
Clicar $p 320 ($(64 + 152)); Start-Sleep 2
Clicar $p 500 330; Start-Sleep 12
Foto 'p3-tocando' $p
Start-Sleep 8; Foto 'p3b-tocando' $p
Nota "midia: $(Get-Content C:\wacos-teste\midia.txt -ErrorAction SilentlyContinue)"
Nota "dispositivos: $((Get-CimInstance Win32_SoundDevice | ForEach-Object { $_.Name }) -join ', ')"
Nota "podcasts.txt: $((Get-Content "$env:APPDATA\Shell\podcasts.txt" -ErrorAction SilentlyContinue | ForEach-Object { if ($_.Length -gt 90) { $_.Substring(0,90) } else { $_ } }) -join ' / ')"
Fechar $p
