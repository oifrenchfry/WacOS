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

# ---- Stickies
$st = "$dados\adesivos"
$img = "$dados\quadro.png"
$b = New-Object Drawing.Bitmap 160, 90; $g = [Drawing.Graphics]::FromImage($b); $g.Clear([Drawing.Color]::SteelBlue); $g.FillEllipse([Drawing.Brushes]::Gold, 40, 10, 70, 70); $g.Dispose(); $b.Save($img); $b.Dispose()
Set-Content "$dados\lista.txt" "Imported note`r`nsecond line"
$p = Abrir 'WacOSStickies' @('--dados', $st); Frente $p
Teclas '^a{DEL}' 500; Teclas 'Shopping{ENTER}' 500; Teclas '^+8' 800; Teclas 'Milk{ENTER}Coffee{ENTER}' 1200
$c = Cliente $p; Dir $p ($c.R / 2) ($c.B / 2); Menu 10; Start-Sleep 2; Teclas "$img{ENTER}" 2500
Nota "stickies janela=$($c.R)x$($c.B)"
Foto '01-stickies-imagem' $p
Teclas '^q' 2500; if (-not $p.HasExited) { $p.Kill() }

# ---- Chess
Remove-Item "$env:APPDATA\Shell\xadrez.txt" -ErrorAction SilentlyContinue
$p = Abrir 'WacOSChess' $null; Frente $p
$c = Cliente $p
function Casa($col, $lin) {
  $area = $c.R - 270; $lado = [Math]::Floor([Math]::Min(($area - 32) / 8, ($c.B - 80) / 8)); $x0 = [Math]::Round(($area - 8*$lado) / 2); $y0 = [Math]::Round(52 + ($c.B - 52 - 8*$lado) / 2 - 4)
  Clicar $p ($x0 + $col*$lado + $lado/2) ($y0 + (7-$lin)*$lado + $lado/2)
}
function MenuX($teclas) { Clicar $p ($c.R - 28) 26; Teclas $teclas 1200 }
Casa 4 1; Casa 4 3; Start-Sleep 4
MenuX '{DOWN 3}{ENTER}'; MenuX '{DOWN 2}{RIGHT}{DOWN}{ENTER}'
$pgn = "$dados\partida.pgn"
Teclas '^s' 2000; Teclas "$pgn{ENTER}" 2000
Nota "pgn: $((Get-Content $pgn -ErrorAction SilentlyContinue) -join ' | ')"
# Crazyhouse: e4 d5 exd5 contra duas pessoas
MenuX '{DOWN 3}{ENTER}'
MenuX '{DOWN}{RIGHT}{DOWN}{ENTER}'; Teclas '{ENTER}' 1200
$pw = $c.R - 270 + 8; $segW = ($c.R - 16 - $pw) / 2
Clicar $p ($pw + 1.5*$segW) (52 + 4 + 48 + 14 + 20 + 13)
function CasaM($col, $lin) {
  $area = $c.R - 270; $lado = [Math]::Floor([Math]::Min(($area - 32) / 8, ($c.B - 80) / 9.5)); $x0 = [Math]::Round(($area - 8*$lado) / 2); $y0 = [Math]::Round(52 + ($c.B - 52 - 9.5*$lado) / 2 - 4) + 0.75*$lado
  Clicar $p ($x0 + $col*$lado + $lado/2) ($y0 + (7-$lin)*$lado + $lado/2)
}
CasaM 4 1; CasaM 4 3; CasaM 3 6; CasaM 3 4; CasaM 4 3; CasaM 3 4
Nota "xadrez: $((Get-Content "$env:APPDATA\Shell\xadrez.txt") -join ' / ')"
Teclas '^o' 2000; Teclas "$pgn{ENTER}" 2500
Nota "depois de abrir: $((Get-Content "$env:APPDATA\Shell\xadrez.txt") -join ' / ')"
Foto '02-chess-pgn-aberto' $p
Fechar $p

# ---- Voice Memos (sem som no runner: uma gravação pronta)
$gr = "$dados\gravacoes"; New-Item -ItemType Directory -Force $gr | Out-Null
$n = 44100 * 12
$ms = New-Object IO.MemoryStream; $bw = New-Object IO.BinaryWriter $ms
$bw.Write([char[]]'RIFF'); $bw.Write([uint32](36 + $n*2)); $bw.Write([char[]]'WAVEfmt '); $bw.Write([uint32]16); $bw.Write([uint16]1); $bw.Write([uint16]1); $bw.Write([uint32]44100); $bw.Write([uint32]88200); $bw.Write([uint16]2); $bw.Write([uint16]16); $bw.Write([char[]]'data'); $bw.Write([uint32]($n*2))
foreach ($i in 0..($n-1)) { $env_ = [Math]::Abs([Math]::Sin($i / 14000.0)) * (0.3 + 0.7 * [Math]::Abs([Math]::Sin($i / 3100.0))); $bw.Write([int16](26000 * $env_ * [Math]::Sin($i * 0.0627))) }
$bw.Flush(); [IO.File]::WriteAllBytes("$gr\Interview.wav", $ms.ToArray())
$p = Abrir 'WacOSVoiceMemos' @('--dados', $gr); Frente $p
$c = Cliente $p
Teclas '^d' 1500
Foto '03-memos' $p
Clicar $p 140 68; Menu 3; Teclas 'Work{ENTER}' 1500
Clicar $p 140 68; Start-Sleep 1; Foto '04-memos-menu-pastas'; Teclas '{ESC}' 600
Clicar $p 140 68; Menu 1
Dir $p 140 150; Start-Sleep 1; Foto '05-memos-menu-gravacao'; Teclas '{DOWN 5}{ENTER}' 1500
Foto '06-memos-depois' $p
Nota "gravacoes: $((Get-ChildItem $gr -Recurse -Name) -join ' | ')"
Fechar $p

# ---- Stocks
Remove-Item "$env:APPDATA\Shell\bolsa.txt" -ErrorAction SilentlyContinue
$p = Abrir 'WacOSStocks' $null; Frente $p; Start-Sleep 14
$c = Cliente $p
Clicar $p 100 (170 + 3*56 + 12); Start-Sleep 9; Foto '07-stocks' $p
$larg = [Math]::Min(($c.R - 28 - 318) / 11, 58)
Clicar $p (318 + 9*$larg + $larg/2) 128; Start-Sleep 7; Foto '08-stocks-10a' $p
$o = New-Object U+POINT; [U]::ClientToScreen($p.MainWindowHandle, [ref]$o) | Out-Null
[U]::SetCursorPos($o.X + 600, $o.Y + 300) | Out-Null; foreach ($i in 1..4) { [U]::mouse_event(0x800, 0, 0, -120, [IntPtr]::Zero); Start-Sleep -Milliseconds 150 }; Start-Sleep 2; Foto '09-stocks-rolado' $p
Fechar $p

# ---- Font Book
Remove-Item "$env:APPDATA\Shell\fontes-*.txt" -ErrorAction SilentlyContinue
$fonte = (Resolve-Path "$PWD\..\icones\system1\ChicagoFLF.ttf").Path
$p = Abrir 'WacOSFontBook' "`"$fonte`""; Teclas '{ENTER}' 3000; Frente $p
$c = Cliente $p
$busca = [Math]::Max(120, [Math]::Min(220, $c.R - 190 - 360))
function Vista($k) { Clicar $p ($c.R - 12 - $busca - 118 + 36*$k + 16) 26 }
Clicar $p 100 215; Menu 1; Start-Sleep 1; Teclas 'My set{ENTER}' 1200
Clicar $p 100 66; Vista 0; Start-Sleep 1; Foto '10-fontbook-grade' $p
Vista 2; Start-Sleep 1; Foto '11-fontbook-lista' $p
Clicar $p 100 95; Clicar $p 300 79; Start-Sleep 1; Foto '12-fontbook-ficha' $p
Clicar $p 218 26; Start-Sleep 1
Dir $p 300 79; Start-Sleep 2; Foto '13-fontbook-menu'; Teclas '{DOWN 6}{ENTER}' 2500
Nota "desativadas: $((Get-Content "$env:APPDATA\Shell\fontes-desativadas.txt" -ErrorAction SilentlyContinue) -join ' / ') | colecoes: $((Get-Content "$env:APPDATA\Shell\fontes-colecoes.txt" -ErrorAction SilentlyContinue) -join ' / ')"
Foto '14-fontbook-depois' $p
Fechar $p
Get-ChildItem $fotos | ForEach-Object { Nota "$($_.Name) $($_.Length)" }
