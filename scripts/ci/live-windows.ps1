# Hotkey and paste against a real Windows desktop. For a disposable machine: it types into a text box it opens.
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
Check ($events -match 'Pressed\(Hold\)' -and $events -match 'Released\(Hold\)') 'hold hotkey: press and release'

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
Check ((Get-Content -Raw "$Out/deliver.txt") -match 'focused_app: Some') 'focused app'
if ($bad) { exit 1 }
