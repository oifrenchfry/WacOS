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

# ---------------- which password-protected PDFs does Windows open?
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$null = [Windows.Data.Pdf.PdfDocument,Windows.Data.Pdf,ContentType=WindowsRuntime]
$null = [Windows.Storage.StorageFile,Windows.Storage,ContentType=WindowsRuntime]
$null = [Windows.Storage.FileProperties.VideoProperties,Windows.Storage,ContentType=WindowsRuntime]
$asTask = ([System.WindowsRuntimeSystemExtensions].GetMethods() | ? { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' })[0]
function Await($op, $type) { $t = $asTask.MakeGenericMethod($type).Invoke($null, @($op)); [void]$t.Wait(30000); $t.Result }
function Code($e) { while ($e.InnerException) { $e = $e.InnerException }; '0x{0:X8}' -f $e.HResult }
$pdfr = foreach ($nm in 'secret', 'secretr5', 'secret128', 'secretrc4') {
  $f = Await ([Windows.Storage.StorageFile]::GetFileFromPathAsync("$work\$nm.pdf")) ([Windows.Storage.StorageFile])
  $sem = try { $d = Await ([Windows.Data.Pdf.PdfDocument]::LoadFromFileAsync($f)) ([Windows.Data.Pdf.PdfDocument]); "pages=$($d.PageCount)" } catch { Code $_.Exception }
  $com = try { $d = Await ([Windows.Data.Pdf.PdfDocument]::LoadFromFileAsync($f, 'wacos')) ([Windows.Data.Pdf.PdfDocument]); "pages=$($d.PageCount)" } catch { Code $_.Exception }
  "$nm without=$sem with=$com"
}
Write-Output "::notice title=pdf::$($pdfr -join '%0A')"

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
  Click ($r.R - 62) ($r.T + 68); Sleep2 6
  Shot '10-qt-after'
} else { Write-Output '::error::no trim bar window' }
$out = Get-ChildItem $work -Filter '*clip (*).mp4' | Select-Object -First 1
if ($out) {
  $f = Await ([Windows.Storage.StorageFile]::GetFileFromPathAsync($out.FullName)) ([Windows.Storage.StorageFile])
  $vp = Await ($f.Properties.GetVideoPropertiesAsync()) ([Windows.Storage.FileProperties.VideoProperties])
  Write-Output "::notice title=trim::$($out.Name) $($out.Length) bytes, $($vp.Duration.TotalSeconds) s (source 8 s)"
} else { Write-Output "::error::no trimmed file in $work" }
CloseApp
Open 'WacOSQuickTime.exe' 'QuickTimeJanela' $null 900 600
Keys '^%+n'; Sleep2 3
Shot '11-qt-audio-no-mic'
CloseApp

# ---------------- Preview
Open 'WacOSPreview.exe' 'PreVisualizacaoJanela' @("`"$work\test.pdf`"") 1000 720
Sleep2 3
Click 320 535
Keys 'Jane Appleseed{ENTER}'; Sleep2 2
Click 320 620; Sleep2 2
Shot '12-pv-form'
Click 700 350 -right
Shot '13-pv-page-menu'
Keys '{ESC}'
Keys '^s'; Sleep2 3
CloseApp
Open 'WacOSPreview.exe' 'PreVisualizacaoJanela' @("`"$work\test.pdf`"") 1000 720
Sleep2 3
Shot '14-pv-saved-reopened'
CloseApp
Open 'WacOSPreview.exe' 'PreVisualizacaoJanela' @("`"$work\secret128.pdf`"") 1000 720
Sleep2 3
Shot '15-pv-password'
Keys 'wacos{ENTER}'; Sleep2 4
Shot '16-pv-unlocked'
CloseApp

# ---------------- Notes (window left where it opens)
Open 'WacOSNotes.exe' 'NotasJanela' $null $null
Sleep2 3
Keys '^n'; Sleep2 1
Keys 'Secret diary{ENTER}only I should read this'; Sleep2 3
Click 320 130 -right
Click 365 290
Shot '17-notes-new-password'
Keys 'abc123{ENTER}'; Sleep2 1.5
Shot '18-notes-again'
Keys 'abc123{ENTER}'; Sleep2 2
Shot '19-notes-locked-open'
Click 320 130 -right
Shot '20-notes-menu-locked'
Keys '{ESC}'
CloseApp
Open 'WacOSNotes.exe' 'NotasJanela' $null $null
Sleep2 3
Click 320 130
Shot '21-notes-after-restart'
Keys '{ENTER}'; Sleep2 1.5
Keys 'abc123{ENTER}'; Sleep2 2
Shot '22-notes-unlocked'
CloseApp
$nf = Get-ChildItem "$env:APPDATA","$env:USERPROFILE\Documents" -Recurse -File -ErrorAction SilentlyContinue | ? { $_.Name -match '\.(txt|md|nota)$' } | Select-String -Pattern 'only I should read' -List -ErrorAction SilentlyContinue
Write-Output "::notice title=plaintext-left::files with the note body in clear: $(($nf | % Path) -join ', ')"
Write-Output "::notice title=files::$(((Get-ChildItem $work -Recurse | % Name) -join ', '))"
