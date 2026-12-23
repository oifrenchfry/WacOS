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
function ClicarDir($p, $x, $y) { Clicar $p $x $y 'dir' }
function Menu($n) { Teclas "{DOWN $n}{ENTER}" 900 }

# ---- Stickies
$st = "$dados\adesivos"
$img = "$dados\quadro.png"
$b = New-Object Drawing.Bitmap 160, 90; $g = [Drawing.Graphics]::FromImage($b); $g.Clear([Drawing.Color]::SteelBlue); $g.FillEllipse([Drawing.Brushes]::Gold, 40, 10, 70, 70); $g.Dispose(); $b.Save($img); $b.Dispose()
Set-Content "$dados\lista.txt" "Imported note`r`nsecond line"
$p = Abrir 'WacOSStickies' @('--dados', $st); Frente $p
Teclas '^a{DEL}' 500; Teclas 'Shopping{ENTER}' 500; Teclas '^+8' 800; Teclas 'Milk{ENTER}Coffee{ENTER}' 1200
$c = Cliente $p; ClicarDir $p ($c.R / 2) ($c.B / 2); Menu 10; Start-Sleep 2; Teclas "$img{ENTER}" 2500
Nota "stickies janela=$($c.R)x$($c.B)"
Foto '01-stickies-imagem' $p
Teclas '^q' 2500; if (-not $p.HasExited) { $p.Kill() }
Nota "stickies arquivos: $((Get-ChildItem $st -Recurse -Name) -join ' | ')"

# ---- Voice Memos (sem som no runner: uma gravação pronta)
$gr = "$dados\gravacoes"; New-Item -ItemType Directory -Force $gr | Out-Null
$n = 44100 * 12
$ms = New-Object IO.MemoryStream; $bw = New-Object IO.BinaryWriter $ms
$bw.Write([char[]]'RIFF'); $bw.Write([uint32](36 + $n*2)); $bw.Write([char[]]'WAVEfmt '); $bw.Write([uint32]16); $bw.Write([uint16]1); $bw.Write([uint16]1); $bw.Write([uint32]44100); $bw.Write([uint32]88200); $bw.Write([uint16]2); $bw.Write([uint16]16); $bw.Write([char[]]'data'); $bw.Write([uint32]($n*2))
foreach ($i in 0..($n-1)) { $env_ = [Math]::Abs([Math]::Sin($i / 14000.0)) * (0.3 + 0.7 * [Math]::Abs([Math]::Sin($i / 3100.0))); $bw.Write([int16](26000 * $env_ * [Math]::Sin($i * 0.0627))) }
$bw.Flush(); [IO.File]::WriteAllBytes("$gr\Interview.wav", $ms.ToArray())
$p = Abrir 'WacOSVoiceMemos' @('--dados', $gr); Frente $p
Clicar $p 140 68; Menu 3; Teclas 'Work{ENTER}' 1500
Clicar $p 140 68; Menu 1
ClicarDir $p 140 150; Start-Sleep 1; Foto '02-memos-menu'; Teclas '{DOWN 5}{ENTER}' 1500
Foto '03-memos-depois' $p
Nota "gravacoes: $((Get-ChildItem $gr -Recurse -Name) -join ' | ')"
Fechar $p

# ---- Font Book
Remove-Item "$env:APPDATA\Shell\fontes-*.txt" -ErrorAction SilentlyContinue
$fonte = (Resolve-Path "$PWD\..\icones\system1\ChicagoFLF.ttf").Path
$p = Abrir 'WacOSFontBook' "`"$fonte`""; Teclas '{ENTER}' 3000; Frente $p
$c = Cliente $p
$busca = [Math]::Max(120, [Math]::Min(220, $c.R - 190 - 360))
function Vista($k) { Clicar $p ($c.R - 12 - $busca - 118 + 36*$k + 16) 26 }
Clicar $p 100 215; Menu 1; Start-Sleep 1; Teclas 'My set{ENTER}' 1200
Clicar $p 100 95; Vista 2; Start-Sleep 1
ClicarDir $p 300 79; Start-Sleep 2; Foto '04-fontbook-menu'; Teclas '{DOWN 6}{ENTER}' 2500
Nota "desativadas: $((Get-Content "$env:APPDATA\Shell\fontes-desativadas.txt" -ErrorAction SilentlyContinue) -join ' / ')"
Foto '05-fontbook-desativada' $p
Clicar $p 100 124; Start-Sleep 1; Clicar $p 100 124; Start-Sleep 1; Foto '06-fontbook-lateral' $p
Fechar $p

# ---- o que o Yahoo manda de valor de mercado e lucro
$ag = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) WacOS-Stocks/1.0'
$agora = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
foreach ($u in @(
  "https://query2.finance.yahoo.com/ws/fundamentals-timeseries/v1/finance/timeseries/AAPL?symbol=AAPL&type=trailingMarketCap&period1=493590000&period2=$agora",
  "https://query1.finance.yahoo.com/ws/fundamentals-timeseries/v1/finance/timeseries/AAPL?symbol=AAPL&type=quarterlyMarketCap,quarterlyPeRatio,annualDilutedEPS&period1=493590000&period2=$agora",
  "https://query1.finance.yahoo.com/ws/fundamentals-timeseries/v1/finance/timeseries/AAPL?symbol=AAPL&type=trailingMarketCap,trailingPeRatio,trailingDilutedEPS&period1=$($agora - 2592000)&period2=$($agora - 86400)",
  "https://query1.finance.yahoo.com/v7/finance/quote?symbols=AAPL")) {
  $r = (curl.exe -s -m 30 -A $ag -w "`n%{http_code}" $u) -join ' '
  if ($r.Length -gt 700) { $r = $r.Substring(0, 450) + ' ... ' + $r.Substring($r.Length - 200) }
  Nota "yahoo $($u.Substring(8, 6)) $($u -replace '.*[?]','') => $r"
}
