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

# ---- Freeform
Remove-Item "$env:APPDATA\Shell\freeform" -Recurse -Force -ErrorAction SilentlyContinue
$p = Abrir 'WacOSFreeform' $null; Tam $p
$c = Cliente $p; Nota "freeform cliente $($c.R)x$($c.B)"
function Ferr($i) { $x = [Math]::Max((220 + $c.R - 428) / 2, 230); $x = [Math]::Min($x, $c.R - 12 - 428); $x += 34*$i; if ($i -ge 8) { $x += 10 }; if ($i -ge 9) { $x += 10 }; Clicar $p ($x + 17) 26 }
Foto 'f0-freeform-vazio' $p
Ferr 1; Arrastar $p @(@(280,140), @(330,100), @(380,160), @(430,100), @(480,160), @(540,110))
Ferr 4; Clicar $p 360 300; Start-Sleep 1; Teclas 'Buy milk' 600; Teclas '{ESC}' 700
Ferr 5; Start-Sleep 1; Teclas '{DOWN 3}{ENTER}' 800; Arrastar $p @(@(560,240), @(700,360))
Ferr 5; Start-Sleep 1; Teclas '{DOWN 6}{ENTER}' 800; Arrastar $p @(@(440,300), @(550,300))
Ferr 6; Clicar $p 300 470; Start-Sleep 1; Teclas 'Plan for Friday' 600; Teclas '{ESC}' 700
Ferr 2; Arrastar $p @(@(290,492), @(500,492))
Foto 'f1-freeform-desenho' $p
$png = "$dados\quadro.png"
Teclas '^e' 2500; Teclas "$png{ENTER}" 3000
Nota "exportado: $((Get-Item $png -ErrorAction SilentlyContinue).Length) bytes"
Nota "quadros: $((Get-ChildItem "$env:APPDATA\Shell\freeform" -Recurse -Name) -join ' | ')"
if (Test-Path $png) { $i_ = [Drawing.Image]::FromFile($png); $b = New-Object Drawing.Bitmap $i_, ([int]($i_.Width)), ([int]($i_.Height)); $g = [Drawing.Graphics]::FromImage($b); $g.Clear([Drawing.Color]::Magenta); $g.DrawImage($i_, 0, 0, $i_.Width, $i_.Height); $b.Save("$fotos\f2-freeform-png.jpg", [Drawing.Imaging.ImageFormat]::Jpeg); $g.Dispose(); $b.Dispose(); $i_.Dispose() }
Teclas '^n' 1200; Ferr 0
Foto 'f3-freeform-novo' $p
Fechar $p

# ---- Books
Remove-Item "$env:APPDATA\Shell\livros.txt", "$env:LOCALAPPDATA\WacOS\Books" -Recurse -Force -ErrorAction SilentlyContinue
Copy-Item "$fix\farol.epub", "$fix\manual.pdf" $dados
$p = Abrir 'WacOSBooks' "`"$dados\farol.epub`""; Start-Sleep 6; Tam $p; Start-Sleep 2
$c = Cliente $p; Nota "books cliente $($c.R)x$($c.B)"
Foto 'b1-livro' $p
Clicar $p ($c.R / 2) ($c.B / 2); Teclas '{RIGHT}' 900; Teclas '{RIGHT}' 1500
Foto 'b2-pagina3' $p
Clicar $p ($c.R - 32) 26; Start-Sleep 1; Foto 'b3-aparencia' $p; Teclas '{DOWN 6}{ENTER}' 2000
Foto 'b4-tema' $p
Teclas '{ESC}' 500; Clicar $p 26 26; Start-Sleep 2
Start-Process "$bin\WacOSBooks.exe" -ArgumentList "`"$dados\manual.pdf`""; Start-Sleep 8; Tam $p; Start-Sleep 2
Foto 'b5-pdf' $p
Clicar $p 26 26; Start-Sleep 2; Foto 'b6-biblioteca' $p
Nota "biblioteca: $((Get-Content "$env:APPDATA\Shell\livros.txt" -ErrorAction SilentlyContinue) -join ' / ')"
Fechar $p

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
Nota "podcasts.txt: $((Get-Content "$env:APPDATA\Shell\podcasts.txt" -ErrorAction SilentlyContinue | ForEach-Object { if ($_.Length -gt 90) { $_.Substring(0,90) } else { $_ } }) -join ' / ')"
Clicar $p 110 67; Teclas 'science' 600; Teclas '{ENTER}' 9000
Foto 'p4-busca' $p
Fechar $p

# ---- TV e Find My (sem conta Apple: só se abrem e mostram o site)
foreach ($e in 'WacOSTV', 'WacOSFindMy') {
  $p = Abrir $e $null; Tam $p; Start-Sleep 18
  Foto "w-$e" $p
  Fechar $p
}
Get-ChildItem $fotos | ForEach-Object { Nota "$($_.Name) $($_.Length)" }
