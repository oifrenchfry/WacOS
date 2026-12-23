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

# ---- Stickies
$st = "$dados\adesivos"
$p = Abrir 'WacOSStickies' @('--dados', $st)
Teclas '^n' 1500; Teclas 'Groceries{ENTER}Milk, eggs and coffee'; Teclas '^2' 800; Teclas '^n' 1500; Teclas 'Call the dentist on Monday'; Teclas '^4' 800; Teclas '^m' 1500
Foto '01-stickies'
Teclas '^q' 2500; $p.Refresh(); Nota "stickies saiu=$($p.HasExited) indice=$((Get-Content "$st\notas.txt") -join ' / ')"
$p = Abrir 'WacOSStickies' @('--dados', $st); Start-Sleep 1; Foto '02-stickies-reaberto'; Teclas '^q' 2000; if (-not $p.HasExited) { $p.Kill() }

# ---- Dictionary
$p = Abrir 'WacOSDictionary' 'apple'; Frente $p; Start-Sleep 6; Foto '03-dictionary' $p
# aba Wikipedia: depois dos botões voltar/avançar
$c = Cliente $p; Clicar $p 420 26; Start-Sleep 5; Foto '04-dictionary-wikipedia' $p
Teclas '^f'; Teclas 'banan' 3500; Foto '05-dictionary-sugestoes' $p
Fechar $p

# ---- Font Book
$p = Abrir 'WacOSFontBook' $null; Frente $p; Foto '06-fontbook' $p
Clicar $p 280 110; Foto '07-fontbook-ficha' $p
Fechar $p
$fonte = (Resolve-Path "$PWD\..\icones\system1\ChicagoFLF.ttf").Path
$p = Abrir 'WacOSFontBook' "`"$fonte`""; Teclas '{ENTER}' 3000; Frente $p
$reg = Get-ItemProperty 'HKCU:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts' -ErrorAction SilentlyContinue
Nota "fonte instalada: arquivo=$(Test-Path "$env:LOCALAPPDATA\Microsoft\Windows\Fonts\ChicagoFLF.ttf") registro=$(($reg.PSObject.Properties | Where-Object Value -like '*ChicagoFLF*' | ForEach-Object Name) -join ',')"
Foto '08-fontbook-instalada' $p
Clicar $p 280 110; Foto '09-fontbook-minha' $p
# lixeira: x0 + 164 na barra
Clicar $p (190 + 12 + 164 + 16) 26; Teclas '{ENTER}' 3000; Foto '10-fontbook-removida' $p
Nota "fonte removida: arquivo ainda existe=$(Test-Path "$env:LOCALAPPDATA\Microsoft\Windows\Fonts\ChicagoFLF.ttf")"
Fechar $p

# ---- Chess
Remove-Item "$env:APPDATA\Shell\xadrez.txt" -ErrorAction SilentlyContinue
$p = Abrir 'WacOSChess' $null; Frente $p
function Casa($p, $col, $lin) {
  $c = Cliente $p; $area = $c.R - 270; $lado = [Math]::Floor([Math]::Min($area - 32, $c.B - 76) / 8); $x0 = [Math]::Round(($area - 8*$lado) / 2); $y0 = [Math]::Round(52 + ($c.B - 52 - 8*$lado) / 2 - 4)
  Clicar $p ($x0 + $col*$lado + $lado/2) ($y0 + (7-$lin)*$lado + $lado/2)
}
Casa $p 4 1; Casa $p 4 3; Start-Sleep 4; Casa $p 6 0
Foto '11-chess' $p
Nota "xadrez: $((Get-Content "$env:APPDATA\Shell\xadrez.txt") -join ' / ')"
Fechar $p

# ---- Voice Memos (o runner não tem som: uma gravação pronta para a lista, e o aviso do microfone)
$gr = "$dados\gravacoes"; New-Item -ItemType Directory -Force $gr | Out-Null
$n = 44100 * 12
$ms = New-Object IO.MemoryStream; $bw = New-Object IO.BinaryWriter $ms
$bw.Write([char[]]'RIFF'); $bw.Write([uint32](36 + $n*2)); $bw.Write([char[]]'WAVEfmt '); $bw.Write([uint32]16); $bw.Write([uint16]1); $bw.Write([uint16]1); $bw.Write([uint32]44100); $bw.Write([uint32]88200); $bw.Write([uint16]2); $bw.Write([uint16]16); $bw.Write([char[]]'data'); $bw.Write([uint32]($n*2))
foreach ($i in 0..($n-1)) { $env_ = [Math]::Abs([Math]::Sin($i / 14000.0)) * (0.3 + 0.7 * [Math]::Abs([Math]::Sin($i / 3100.0))); $bw.Write([int16](26000 * $env_ * [Math]::Sin($i * 0.0627))) }
$bw.Flush(); [IO.File]::WriteAllBytes("$gr\Interview.wav", $ms.ToArray())
$p = Abrir 'WacOSVoiceMemos' @('--dados', $gr); Frente $p; Foto '12-voicememos' $p
$c = Cliente $p; Clicar $p ($c.R - 12 - 80 - 16) 26
Clicar $p ($c.R - 28 - 40) 200
Foto '13-voicememos-aparar' $p
# salvar a cópia aparada
Clicar $p ((280 + $c.R) / 2 + 40) ($c.B - 56)
Nota "gravacoes: $((Get-ChildItem $gr | ForEach-Object { "$($_.Name)=$($_.Length)" }) -join ' ')"
Clicar $p 140 ($c.B - 42); Start-Sleep 2; Foto '14-voicememos-microfone' $p
Teclas '{ESC}' 800
Fechar $p

# ---- Stocks
Remove-Item "$env:APPDATA\Shell\bolsa.txt" -ErrorAction SilentlyContinue
$p = Abrir 'WacOSStocks' $null; Frente $p; Start-Sleep 12; Foto '15-stocks' $p
# período 6M (4º)
Clicar $p (290 + 28 + 3*58 + 29) 174; Start-Sleep 5; Clicar $p 100 (92 + 3*56 + 20); Start-Sleep 6
$c = Cliente $p; [U]::SetCursorPos(600, 330) | Out-Null; Start-Sleep 1; Foto '16-stocks-6m' $p
Clicar $p 120 68; Teclas 'tesla' 5000; Foto '17-stocks-busca' $p
Teclas '{ENTER}' 6000; Foto '18-stocks-adicionada' $p
Nota "bolsa: $((Get-Content "$env:APPDATA\Shell\bolsa.txt") -join ' / ')"
Fechar $p
Get-ChildItem $fotos | ForEach-Object { Nota "$($_.Name) $($_.Length)" }
