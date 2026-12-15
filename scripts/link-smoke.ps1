param([ValidateSet('light','dark')][string]$Theme = 'light', [string]$Exe = "$PSScriptRoot\..\target\release\feathermd.exe", [string]$Output = "$PSScriptRoot\..\test-artifacts\links", [switch]$AllowDesktopUi, [switch]$SecondaryMonitor)
# Links to other files: Markdown, text and log files open in the reader (Backspace
# returns); programs, scripts and missing files never run and never empty the page.
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/require-ui-test-host.ps1" -AllowDesktopUi:$AllowDesktopUi -SecondaryMonitor:$SecondaryMonitor -Exe $Exe
Add-Type @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class LinkSmoke {
 public delegate bool EnumProc(IntPtr hwnd, IntPtr data);
 [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc proc, IntPtr data);
 [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
 [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr hwnd, StringBuilder text, int size);
 [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowTextW(IntPtr hwnd, StringBuilder text, int size);
 [DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr hwnd, uint msg, IntPtr wp, IntPtr lp);
 [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr hwnd, uint msg, IntPtr wp, IntPtr lp);
 [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
 [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
 public static string Title(IntPtr hwnd) { var s = new StringBuilder(512); GetWindowTextW(hwnd, s, s.Capacity); return s.ToString(); }
 public static IntPtr Find(uint pid) {
  IntPtr found = IntPtr.Zero;
  EnumWindows((h,d) => { uint p; GetWindowThreadProcessId(h, out p); var c = new StringBuilder(128); GetClassNameW(h, c, c.Capacity); if (p == pid && c.ToString() == "FeatherMD.Native.Reader") { found = h; return false; } return true; }, IntPtr.Zero);
  return found;
 }
}
"@
New-Item -ItemType Directory -Path $Output -Force | Out-Null
$Output = (Resolve-Path -LiteralPath $Output).Path
$Exe = (Resolve-Path -LiteralPath $Exe).Path
$ini = Join-Path (Split-Path $Exe) 'FeatherMD.ini'
if (Test-Path -LiteralPath $ini) { throw 'Refusing to overwrite existing portable settings' }
$utf8 = [Text.UTF8Encoding]::new($false)
$snapshot = Join-Path $Output 'links.bmp'
$process = $null; $window = [IntPtr]::Zero; $createdIni = $false
$oldDpi = [LinkSmoke]::SetThreadDpiAwarenessContext([IntPtr](-4))

# Fixtures: a.md links to b.md, to a heading of b.md, to a program and to nothing.
$docs = Join-Path $Output ('docs-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $docs | Out-Null
$a = Join-Path $docs 'a.md'
[IO.File]::WriteAllText($a, (@('# 甲', '', '[去乙](b.md)', '', '[去乙的第二节](b.md#second)', '', '[运行程序](tool.exe)', '', '[缺失文件](gone.md)', '', '结尾。') -join "`n"), $utf8)
$filler = 1..80 | ForEach-Object { "第 $_ 段填充文字，让第二节离开首屏。"; '' }
[IO.File]::WriteAllText((Join-Path $docs 'b.md'), (@('# 乙', '') + $filler + @('## second', '', '第二节正文。') -join "`n"), $utf8)
[IO.File]::WriteAllText((Join-Path $docs 'tool.exe'), 'not a program', $utf8)

function Query([int]$id, [int]$index = 0) { [LinkSmoke]::SendMessageW($window, 0x802a, [IntPtr]$id, [IntPtr]$index).ToInt64() }
function Point([int]$x, [int]$y) { return [int](($y -shl 16) -bor ($x -band 0xffff)) }
function Send([uint32]$msg, [int]$wp, [int]$lp) { [void][LinkSmoke]::SendMessageW($window, $msg, [IntPtr]$wp, [IntPtr]$lp) }
function Title { [LinkSmoke]::Title($window) }
function Idle {
 for ($i = 0; $i -lt 600; $i++) {
  if ($process.HasExited) { throw 'Reader exited unexpectedly' }
  if ((Query 11) -eq 0 -and (Query 2) -gt 0) { Start-Sleep -Milliseconds 80; if ((Query 11) -eq 0) { return } }
  Start-Sleep -Milliseconds 10
 }
 throw 'Reader did not become idle'
}
function WaitTitle([string]$name) {
 for ($i = 0; $i -lt 300; $i++) { if ((Title).StartsWith($name)) { Idle; return }; Start-Sleep -Milliseconds 10 }
 throw "Window title is '$(Title)', expected one starting with $name"
}
function Capture {
 if ([LinkSmoke]::IsWindowVisible($window)) { throw 'Reader became visible' }
 if ((Query 4) -ne 1) { throw 'Internal capture failed' }
}
# The client points that are links, grouped from the top: one point per link.
function Links {
 Capture
 $height = [int](Query 1); $found = @(); $last = -100
 $scale = [double](Query 3) / 96
 for ($y = 0; $y -lt $height; $y += 4) {
  for ($x = 20; $x -lt [int](420 * $scale); $x += 6) {
   if ((Query 89 (Point $x $y)) -eq 1) {
    if ($y - $last -gt (14 * $scale)) { $found += , @($x, ($y + 2)) }
    $last = $y
    break
   }
  }
 }
 return $found
}
function Click($point) {
 $lp = Point $point[0] $point[1]
 Send 0x201 1 $lp
 [void][LinkSmoke]::PostMessageW($window, 0x202, [IntPtr]::Zero, [IntPtr]$lp)
}
function Check([bool]$ok, [string]$what) { if (-not $ok) { throw "FAILED: $what (title '$(Title)')" } ; "ok: $what" }

try {
 [IO.File]::WriteAllText($ini, "theme=$Theme`nlanguage=zh-CN`nfont_size=16`n", $utf8)
 $createdIni = $true
 $env:FEATHERMD_TEST_SNAPSHOT = $snapshot
 $process = Start-Process -FilePath $Exe -ArgumentList ('"' + $a + '"') -WindowStyle Hidden -PassThru
 for ($i = 0; $i -lt 200 -and $window -eq [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 25; $window = [LinkSmoke]::Find($process.Id) }
 if ($window -eq [IntPtr]::Zero) { throw 'Reader window not created' }
 Idle
 Check ((Title).StartsWith('a.md')) 'a.md is open'
 $links = Links
 Check ($links.Count -eq 4) "four links painted (found $($links.Count))"

 # 1. A Markdown file opens in the reader, and Backspace returns.
 Click $links[0]; WaitTitle 'b.md'
 Check ((Title).StartsWith('b.md')) 'link to b.md opens it'
 Send 0x100 0x08 0; WaitTitle 'a.md'
 Check ((Title).StartsWith('a.md')) 'Backspace returns to a.md'

 # 2. A link with a heading opens the file at that heading; Backspace still returns.
 Capture
 Click $links[1]; WaitTitle 'b.md'
 for ($i = 0; $i -lt 300 -and ((Query 9) * 1MB + (Query 14)) -eq 0; $i++) { Start-Sleep -Milliseconds 10 }
 Check ((((Query 9) * 1MB) + (Query 14)) -gt 0) 'link with #second scrolls b.md to the heading'
 Send 0x100 0x08 0; WaitTitle 'a.md'

 # 3. A program is never opened or run; the page stays.
 $before = Query 2
 Capture
 Click $links[2]; Start-Sleep -Milliseconds 400; Idle
 Check ((Title).StartsWith('a.md') -and -not $process.HasExited -and (Query 2) -eq $before) 'link to tool.exe is refused and a.md stays'

 # 4. A missing file is told, and the page it was clicked on stays.
 Capture
 Click $links[3]; Start-Sleep -Milliseconds 400; Idle
 Check ((Title).StartsWith('a.md') -and (Query 2) -eq $before) 'link to a missing file leaves a.md open'

 # 5. Nothing to go back to: nothing happens.
 Send 0x100 0x08 0; Start-Sleep -Milliseconds 300
 Check ((Title).StartsWith('a.md')) 'Backspace without history keeps a.md'
 'LINK SMOKE PASS'
} finally {
 try {
  if ($process -and -not $process.HasExited) {
   [void][LinkSmoke]::PostMessageW($window, 0x10, [IntPtr]::Zero, [IntPtr]::Zero)
   if (-not $process.WaitForExit(5000)) { $process.Kill() }
  }
 } finally {
  if ($createdIni) { Remove-Item -LiteralPath $ini -ErrorAction SilentlyContinue }
  [void][LinkSmoke]::SetThreadDpiAwarenessContext($oldDpi)
  Remove-Item -LiteralPath $docs -Recurse -Force -ErrorAction SilentlyContinue
 }
}
. "$PSScriptRoot/verify-ui-test-host.ps1" -Output $Output -SecondaryMonitor:$SecondaryMonitor
