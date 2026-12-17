# SPDX-License-Identifier: Apache-2.0
# ph end-to-end check on this PC. It opens its own small test window (a text box and
# a button), so no real program or file is touched, and stops at the first failure.
# The window runs in pwsh, which `ph close` spares, hence `close --force` at the end.
# Usage: pwsh -File scripts/ph-uctan-uca.ps1 [path\to\ph.exe]
param([string]$Ph = "ph")

$ErrorActionPreference = 'Stop'
$title = "ph-deneme-" + (Get-Random -Maximum 99999)
$word = "merhaba" + (Get-Random -Maximum 99999)

$form = @"
Add-Type -AssemblyName System.Windows.Forms
`$f = New-Object Windows.Forms.Form -Property @{ Text = '$title'; Width = 520; Height = 260; StartPosition = 'CenterScreen'; TopMost = `$true }
`$box = New-Object Windows.Forms.TextBox -Property @{ Left = 20; Top = 20; Width = 460; Font = New-Object Drawing.Font('Segoe UI', 16) }
`$btn = New-Object Windows.Forms.Button -Property @{ Text = 'Tamam'; Left = 20; Top = 80; Width = 140; Height = 44 }
`$lbl = New-Object Windows.Forms.Label -Property @{ Left = 20; Top = 140; Width = 460; Height = 50; Font = New-Object Drawing.Font('Segoe UI', 16) }
`$btn.Add_Click({ `$lbl.Text = 'basildi ' + `$box.Text })
`$f.Controls.AddRange(@(`$box, `$btn, `$lbl))
`$f.Add_Shown({ `$f.Activate(); `$box.Focus() })
[void]`$f.ShowDialog()
"@
$proc = Start-Process pwsh -ArgumentList '-NoProfile', '-WindowStyle', 'Hidden', '-Command', $form -PassThru

function Run([string[]]$cmd) { (& $Ph @cmd --json | Out-String) | ConvertFrom-Json }

function Step([string]$name, [string[]]$cmd, [scriptblock]$check) {
    Write-Host "...   $name"
    $v = Run $cmd
    $front = (Run @("state")).say
    $pass = $v.ok -and (& $check $v) -and ($name -eq "close" -or $front -match [regex]::Escape($title))
    Write-Host ("{0}  {1,-14} {2,5} ms  {3}" -f ($(if ($pass) { "PASS" } else { "FAIL" })), $name, $v.ms, $v.say)
    if (-not $pass) {
        Write-Host "stopped: '$name' failed or the test window is not in front"
        Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
        exit 1
    }
}

Write-Host "test window: $title (pid $($proc.Id))"
$deadline = (Get-Date).AddSeconds(20)
$seen = $false
while ((Get-Date) -lt $deadline -and -not $seen) {
    $w = Run @("windows")
    $seen = [bool]($w.lines -match [regex]::Escape($title))
    if (-not $seen) { Start-Sleep -Milliseconds 300 }
}
if (-not $seen) {
    Write-Host "FAIL  the test window did not appear; windows now:"
    $w.lines | ForEach-Object { Write-Host $_ }
    Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
    exit 1
}

Step "focus"  @("focus", $title)          { param($v) $true }
Step "type"   @("type", $word)            { param($v) $true }
Step "see"    @("see", "Tamam")           { param($v) $v.lines.Count -gt 0 }
Step "click"  @("click", "Tamam")         { param($v) $true }
Step "read"   @("read")                   { param($v) ($v.say + ($v.lines -join " ")) -match "basildi $word" }
Step "text"   @("text", "basildi")        { param($v) $v.lines.Count -gt 0 }
Step "tap"    @("tap", "Tamam")           { param($v) $true }
Step "key"    @("key", "ctrl+a")          { param($v) $true }
Step "close"  @("close", "--force")                  { param($v) $v.say -match "closed" }

Start-Sleep -Milliseconds 500
if (-not $proc.HasExited) { Stop-Process -Id $proc.Id -Force; Write-Host "FAIL  the test window did not close"; exit 1 }
Write-Host "all steps passed"
exit 0
