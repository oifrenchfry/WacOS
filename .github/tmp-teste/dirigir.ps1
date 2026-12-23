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

# ---- quem segura o arquivo de uma fonte removida?
Add-Type @'
using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class F {
  [DllImport("gdi32.dll", CharSet=CharSet.Unicode)] public static extern bool RemoveFontResourceW(string p);
  [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)] public struct SHFILEOPSTRUCT { public IntPtr hwnd; public uint wFunc; public string pFrom; public string pTo; public ushort fFlags; public bool fAny; public IntPtr map; public string titulo; }
  [DllImport("shell32.dll", CharSet=CharSet.Unicode)] public static extern int SHFileOperationW(ref SHFILEOPSTRUCT op);
  public static string Lixeira(string p) { var o = new SHFILEOPSTRUCT(); o.wFunc = 3; o.pFrom = p + "\0"; o.fFlags = 0x40 | 0x10 | 0x400 | 0x4; int r = SHFileOperationW(ref o); return "ret=0x" + r.ToString("X") + " abortou=" + o.fAny; }
  [StructLayout(LayoutKind.Sequential)] struct UNIQUE { public int pid; public System.Runtime.InteropServices.ComTypes.FILETIME t; }
  [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)] struct INFO { public UNIQUE p; [MarshalAs(UnmanagedType.ByValTStr, SizeConst=256)] public string app; [MarshalAs(UnmanagedType.ByValTStr, SizeConst=64)] public string svc; public int tipo; public uint status; public uint sessao; public bool reinicia; }
  [DllImport("rstrtmgr.dll", CharSet=CharSet.Unicode)] static extern int RmStartSession(out uint h, int f, StringBuilder k);
  [DllImport("rstrtmgr.dll", CharSet=CharSet.Unicode)] static extern int RmRegisterResources(uint h, uint n, string[] files, uint na, IntPtr a, uint ns, string[] s);
  [DllImport("rstrtmgr.dll")] static extern int RmGetList(uint h, out uint need, ref uint n, [In, Out] INFO[] i, ref uint reasons);
  [DllImport("rstrtmgr.dll")] static extern int RmEndSession(uint h);
  public static string Quem(string p) {
    uint h; var k = new StringBuilder(64); if (RmStartSession(out h, 0, k) != 0) return "sem sessao";
    RmRegisterResources(h, 1, new[]{p}, 0, IntPtr.Zero, 0, null);
    uint need = 0, n = 20, why = 0; var v = new INFO[20]; int r = RmGetList(h, out need, ref n, v, ref why); RmEndSession(h);
    var s = new List<string>(); for (int i = 0; i < n && r == 0; i++) s.Add(v[i].p.pid + ":" + v[i].app + "/" + v[i].svc);
    return "r=" + r + " " + string.Join(", ", s);
  }
}
'@
$arq = "$env:LOCALAPPDATA\Microsoft\Windows\Fonts\ChicagoFLF.ttf"
$fonte = (Resolve-Path "$PWD\..\icones\system1\ChicagoFLF.ttf").Path
function Abre($t) { try { $s = [IO.File]::Open($arq, 'Open', 'ReadWrite', 'None'); $s.Close(); "$t abrir-exclusivo=ok" } catch { "$t abrir-exclusivo: $($_.Exception.InnerException.Message)" } }
$p = Abrir 'WacOSFontBook' "`"$fonte`""; Teclas '{ENTER}' 3000; Frente $p
Clicar $p 280 110
Clicar $p (190 + 12 + 164 + 16) 26; Teclas '{ENTER}' 3000
Nota "com o app: existe=$(Test-Path $arq) quem=$([F]::Quem($arq))"
Nota (Abre 'com o app')
Fechar $p; Start-Sleep 3
Nota "app fechado: existe=$(Test-Path $arq) quem=$([F]::Quem($arq))"
Nota (Abre 'app fechado')
Nota "RemoveFontResource a mais: $((1..4 | ForEach-Object { [F]::RemoveFontResourceW($arq) }) -join ',')"
Nota (Abre 'depois do RemoveFontResource')
Nota "lixeira: $([F]::Lixeira($arq)) existe=$(Test-Path $arq)"
if (Test-Path $arq) {
  try { Move-Item $arq "$arq.velho" -ErrorAction Stop; Nota "renomear: ok"; try { Remove-Item "$arq.velho" -Force -ErrorAction Stop; Nota "apagar renomeado: ok" } catch { Nota "apagar renomeado: $($_.Exception.Message)" } } catch { Nota "renomear: $($_.Exception.Message)" }
  Get-Service FontCache | ForEach-Object { Nota "FontCache=$($_.Status)" }
}
