# Hotkey, paste and the pill against a real Windows desktop. For a disposable machine: it types into a text box it opens.
param([string]$Out = 'live-out')
$ErrorActionPreference = 'Stop'
if ($env:CI -ne 'true') { throw 'live-windows: only on a CI runner' }
New-Item -ItemType Directory -Force $Out | Out-Null
cargo build -p vf-input --example listen -p vf-output --example deliver
if ($LASTEXITCODE) { throw 'build failed' }
$bin = Join-Path ($env:CARGO_TARGET_DIR ?? 'target') 'debug/examples'
$bad = $false
function Check($ok, $name) { if ($ok) { "PASS $name" } else { "FAIL $name"; $script:bad = $true } }

Add-Type -Namespace Win32 -Name Keys -MemberDefinition '[DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, System.UIntPtr extra);'
function Key($vk, $up) { [Win32.Keys]::keybd_event($vk, 0, $(if ($up) { 2 } else { 0 }), [UIntPtr]::Zero) }

$listen = Start-Process "$bin/listen.exe" -ArgumentList 'win', '8' -PassThru -NoNewWindow -RedirectStandardOutput "$Out/listen.txt"
Start-Sleep 3
Key 0x11 $false; Key 0x5B $false # Ctrl, Win
Start-Sleep -Milliseconds 600
Key 0x5B $true; Key 0x11 $true
$listen.WaitForExit()
$events = Get-Content -Raw "$Out/listen.txt"
$events
Check ($events -match 'Down\(Hold\)' -and $events -match 'Up \{ action: Hold') 'hold hotkey: press and release'

# A WinForms text box in a separate process stands in for the target app and writes what it received to a file.
$text = "VoiceFlow h$([char]0xE9)llo w$([char]0xF6)rld"
$target = @"
Add-Type -AssemblyName System.Windows.Forms
`$f = New-Object Windows.Forms.Form; `$f.TopMost = `$true; `$f.Text = 'vf-target'
`$b = New-Object Windows.Forms.TextBox; `$b.Multiline = `$true; `$b.Dock = 'Fill'; `$f.Controls.Add(`$b)
`$t = New-Object Windows.Forms.Timer; `$t.Interval = 12000
`$t.Add_Tick({ [IO.File]::WriteAllText('$((Resolve-Path $Out).Path)\received.txt', `$b.Text); `$f.Close() }); `$t.Start()
`$f.Add_Shown({ `$f.Activate(); `$b.Focus() }); [void]`$f.ShowDialog()
"@
Set-Content "$Out/target.ps1" $target
$form = Start-Process pwsh -ArgumentList '-STA', '-File', "$Out/target.ps1" -PassThru
Start-Sleep 5
& "$bin/deliver.exe" $text *> "$Out/deliver.txt"
Get-Content "$Out/deliver.txt"
$form.WaitForExit()
$got = if (Test-Path "$Out/received.txt") { [IO.File]::ReadAllText((Resolve-Path "$Out/received.txt")) } else { '' }
Check ($got -eq $text) "paste into a text box (got '$got')"
Check ((Get-Content -Raw "$Out/deliver.txt") -match 'target Some\(.*AppId\("pwsh.exe"\)') 'focused app'

# The app itself. A file plays instead of the microphone, and no speech model is there: the pill shows that VoiceFlow
# listens all the same.
pnpm -C app exec tauri build --debug --no-bundle --features e2e
if ($LASTEXITCODE) { throw 'app build failed' }
$vf = Join-Path (Resolve-Path ($env:CARGO_TARGET_DIR ?? 'target')) 'debug/voiceflow.exe'
$full = (Resolve-Path $Out).Path
$env:VOICEFLOW_DATA_DIR = Join-Path ([IO.Path]::GetTempPath()) "vf-live-$PID"
python scripts/ci/pill_picture.py wav "$full/tone.wav"
Add-Type -Namespace Win32 -Name Win -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern System.IntPtr FindWindowW(string cls, string title);
[DllImport("user32.dll")] public static extern int GetWindowLongW(System.IntPtr w, int index);
[DllImport("user32.dll")] public static extern System.IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
'@
[void][Win32.Win]::SetProcessDPIAware() # so a picture is taken in the pixels the pill is placed in
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
function Shot($name, $x, $y, $w, $h) {
  $b = New-Object Drawing.Bitmap $w, $h, ([Drawing.Imaging.PixelFormat]::Format24bppRgb)
  $g = [Drawing.Graphics]::FromImage($b)
  $g.CopyFromScreen($x, $y, 0, 0, $b.Size)
  $b.Save("$full/$name.bmp", [Drawing.Imaging.ImageFormat]::Bmp)
  $g.Dispose(); $b.Dispose()
}
# A first start with a command opens no window.
$app = Start-Process $vf -ArgumentList 'ptt', 'cancel' -PassThru -WindowStyle Hidden -RedirectStandardOutput "$full/app.txt" -RedirectStandardError "$full/app-errors.txt"
try {
  $log = Join-Path $env:VOICEFLOW_DATA_DIR 'logs/voiceflow.log'
  $at = $null
  foreach ($i in 1..60) {
    if ((Test-Path $log) -and ($m = Select-String -Path $log -Pattern 'pill placed at (-?\d+),(-?\d+)' | Select-Object -Last 1)) { $at = $m.Matches[0].Groups; break }
    Start-Sleep 1
  }
  Check ($null -ne $at) 'the pill was placed'
  if ($at) {
    Start-Sleep 5
    $x = [int]$at[1].Value; $y = [int]$at[2].Value
    $pill = [Win32.Win]::FindWindowW([NullString]::Value, 'VoiceFlow Test overlay')
    # Clicks go through it, it is see-through, it never becomes the active window, and it is on top.
    $style = [Win32.Win]::GetWindowLongW($pill, -20)
    foreach ($bit in @{ WS_EX_TRANSPARENT = 0x20; WS_EX_LAYERED = 0x80000; WS_EX_NOACTIVATE = 0x8000000; WS_EX_TOPMOST = 0x8 }.GetEnumerator()) {
      Check (($style -band $bit.Value) -ne 0) "the pill's window has $($bit.Key)"
    }
    $front = [Win32.Win]::GetForegroundWindow()
    Shot 'pill-before' $x $y 400 104
    Start-Process $vf -ArgumentList 'ptt', 'start', '--audio-file', "`"$full/tone.wav`"" -Wait -WindowStyle Hidden
    Start-Sleep 3
    Shot 'pill-after' $x $y 400 104
    $s = [Windows.Forms.Screen]::PrimaryScreen.Bounds
    Shot 'pill-screen' $s.X $s.Y $s.Width $s.Height
    Check ([Win32.Win]::GetForegroundWindow() -eq $front) 'the pill leaves the active window alone'
    Start-Process $vf -ArgumentList 'ptt', 'cancel' -Wait -WindowStyle Hidden
    python scripts/ci/pill_picture.py diff "$full/pill-before.bmp" "$full/pill-after.bmp"
    Check ($LASTEXITCODE -eq 0) "the pill is at $x,$y"
  }
  if (Test-Path $log) { Copy-Item $log "$full/voiceflow.log" }
} finally {
  Stop-Process -Id $app.Id -Force -ErrorAction SilentlyContinue
}
if ($bad) { exit 1 }
