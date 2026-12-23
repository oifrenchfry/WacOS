$ErrorActionPreference = 'Continue'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -TypeDefinition @"
using System; using System.Runtime.InteropServices;
public class W {
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f,int x,int y,int d,UIntPtr e);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h,int x,int y,int w,int hh,bool r);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr p, IntPtr a, string c, string t);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L; public int T; public int R; public int B; }
}
"@
$bin = "$env:GITHUB_WORKSPACE\rust-teste\target\release"
$shots = "$env:GITHUB_WORKSPACE\shots"; New-Item -ItemType Directory -Force $shots | Out-Null
$work = "$env:RUNNER_TEMP\w"; New-Item -ItemType Directory -Force $work | Out-Null
Copy-Item "$env:GITHUB_WORKSPACE\.tmp-ci\*.pdf","$env:GITHUB_WORKSPACE\.tmp-ci\clip.mp4" $work
function Sleep2($s = 1.5) { Start-Sleep -Milliseconds ($s * 1000) }
function Jpg($b, $name) {
  $enc = [Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | ? MimeType -eq 'image/jpeg'
  foreach ($q in 70, 55, 40, 28) {
    $p = New-Object Drawing.Imaging.EncoderParameters 1
    $p.Param[0] = New-Object Drawing.Imaging.EncoderParameter ([Drawing.Imaging.Encoder]::Quality), ([long]$q)
    $small = New-Object Drawing.Bitmap 820, 615; $g2 = [Drawing.Graphics]::FromImage($small); $g2.InterpolationMode = 'HighQualityBicubic'; $g2.DrawImage($b, 0, 0, 820, 615); $g2.Dispose()
    $small.Save("$shots\$name.jpg", $enc, $p); $small.Dispose()
    if ((Get-Item "$shots\$name.jpg").Length -lt 48000) { break }
  }
}
function Shot($name) {
  $b = New-Object Drawing.Bitmap 1024, 768; $g = [Drawing.Graphics]::FromImage($b)
  $g.CopyFromScreen(0, 0, 0, 0, $b.Size); $g.Dispose(); Jpg $b $name; $b.Dispose()
}
# screen coordinates; every window is moved to 0,0 first
function Click($x, $y, [switch]$right) {
  [void][W]::SetCursorPos($x, $y); Sleep2 0.3
  $d = 2; $u = 4; if ($right) { $d = 8; $u = 16 }
  [W]::mouse_event($d, 0, 0, 0, [UIntPtr]::Zero); Sleep2 0.1; [W]::mouse_event($u, 0, 0, 0, [UIntPtr]::Zero); Sleep2 1.2
}
function Keys($k) { [Windows.Forms.SendKeys]::SendWait($k); Sleep2 0.8 }
function Open($exe, $cls, $argv, $w = 1000, $h = 720) {
  if ($argv) { $script:proc = Start-Process "$bin\$exe" -ArgumentList $argv -PassThru } else { $script:proc = Start-Process "$bin\$exe" -PassThru }
  $hw = [IntPtr]::Zero
  foreach ($i in 1..80) { $hw = [W]::FindWindow($cls, [NullString]::Value); if ($hw -ne [IntPtr]::Zero) { break }; Start-Sleep -Milliseconds 250 }
  Sleep2 3
  if ($hw -eq [IntPtr]::Zero) { Write-Output "::error::$exe no window (exited=$($script:proc.HasExited) code=$($script:proc.ExitCode))"; return }
  $script:hwnd = $hw
  if ($w) { [void][W]::MoveWindow($hw, 0, 0, $w, $h, $true) }
  [void][W]::SetForegroundWindow($hw); Sleep2 1.5
}
function CloseApp { if ($script:proc -and -not $script:proc.HasExited) { Stop-Process -Id $script:proc.Id -Force }; Sleep2 1 }

Add-Type -AssemblyName System.Runtime.WindowsRuntime
$null = [Windows.Storage.StorageFile,Windows.Storage,ContentType=WindowsRuntime]
$null = [Windows.Storage.FileProperties.VideoProperties,Windows.Storage,ContentType=WindowsRuntime]
$asTask = ([System.WindowsRuntimeSystemExtensions].GetMethods() | ? { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' })[0]
function Await($op, $type) { $t = $asTask.MakeGenericMethod($type).Invoke($null, @($op)); [void]$t.Wait(30000); $t.Result }
# ---------------- QuickTime trim
function BarRect {
  $h = [IntPtr]::Zero
  while ($true) {
    $h = [W]::FindWindowEx([IntPtr]::Zero, $h, 'QuickTimeBarra', [NullString]::Value)
    if ($h -eq [IntPtr]::Zero) { return $null }
    $r = New-Object W+RECT; [void][W]::GetWindowRect($h, [ref]$r)
    if ([W]::IsWindowVisible($h) -and ($r.B - $r.T) -ge 80 -and ($r.B - $r.T) -le 100) { return $r }
  }
}
function Drag($x1, $y, $x2) {
  [void][W]::SetCursorPos($x1, $y); Sleep2 0.4; [W]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Sleep2 0.2
  foreach ($k in 1..10) { [void][W]::SetCursorPos([int]($x1 + ($x2 - $x1) * $k / 10), $y); Sleep2 0.08 }
  [W]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Sleep2 1
}
Open 'WacOSQuickTime.exe' 'QuickTimeJanela' @("`"$work\clip.mp4`"") 900 600
Shot '07-qt-open'
Keys '^t'; Sleep2 2
Shot '08-qt-trim'
$r = BarRect
if ($r) {
  Drag ($r.R - 21) ($r.T + 29) ($r.L + 280)
  Shot '09-qt-dragged'
  Click ($r.R - 62) ($r.T + 68); Sleep2 3
  Keys '{ENTER}'; Sleep2 8
  Shot '10-qt-after'
} else { Write-Output '::error::no trim bar window' }
$out = Get-ChildItem $work, "$env:USERPROFILE\Documents", "$env:USERPROFILE\Videos" -Filter 'clip (*).mp4' -ErrorAction SilentlyContinue | Select-Object -First 1
if ($out) {
  $f = Await ([Windows.Storage.StorageFile]::GetFileFromPathAsync($out.FullName)) ([Windows.Storage.StorageFile])
  $vp = Await ($f.Properties.GetVideoPropertiesAsync()) ([Windows.Storage.FileProperties.VideoProperties])
  Write-Output "::notice title=trim::$($out.FullName) $($out.Length) bytes, $($vp.Duration.TotalSeconds) s (source 8 s)"
} else { Write-Output "::error::no trimmed file in $work" }
CloseApp
# ---------------- Preview: a PDF 2.0 (AES-256) password
# the Await helpers are needed above for the trim
Open 'WacOSPreview.exe' 'PreVisualizacaoJanela' @("`"$work\secret.pdf`"") 1000 720
Sleep2 3
Shot '15-pv-password'
Keys 'nope{ENTER}'; Sleep2 3
Shot '16-pv-wrong'
Keys 'wacos{ENTER}'; Sleep2 4
Shot '17-pv-unlocked'
CloseApp
Write-Output "::notice title=files::$(((Get-ChildItem $work -Recurse | % Name) -join ', '))"
