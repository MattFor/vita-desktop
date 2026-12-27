# Installs, updates and removes the setup silently, for the user who runs it. For the CI and for test machines: it deletes
# the app and its settings at the end, and refuses to start where they are already.
#
#   packaging/windows/test.ps1 SETUP BINARY PICTURES   PICTURES: a folder for pictures of the windows
param(
    [Parameter(Mandatory = $true)][string]$Setup,
    [Parameter(Mandatory = $true)][string]$Binary,
    [Parameter(Mandatory = $true)][string]$Pictures
)
$ErrorActionPreference = 'Stop'

$folder = Join-Path $env:LOCALAPPDATA 'Programs\Vita Desktop'
$program = Join-Path $folder 'vita-desktop.exe'
$entry = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Vita Desktop.lnk'
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Vita Desktop'
$settings = Join-Path $env:APPDATA 'vita-desktop'
$version = (Select-String -Path (Join-Path $PSScriptRoot '..\..\Cargo.toml') -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value

function Check([string]$What, [bool]$Holds) {
    if (-not $Holds) { throw "failed: $What" }
    Write-Output "ok: $What"
}
function Run([string]$File, [string]$Options) {
    (Start-Process $File -ArgumentList $Options -Wait -PassThru).ExitCode
}
function Same { (Get-FileHash $program).Hash -eq (Get-FileHash $Binary).Hash }
# Starts a program, takes a picture of the screen, and leaves the program open.
function Show([string]$File, [string]$Options, [string]$Name, [int]$Seconds) {
    $shown = Start-Process $File -ArgumentList $Options -PassThru
    Start-Sleep $Seconds
    $screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $image = New-Object System.Drawing.Bitmap $screen.Width, $screen.Height
    [System.Drawing.Graphics]::FromImage($image).CopyFromScreen(0, 0, 0, 0, $image.Size)
    $image.Save((Join-Path $Pictures "$Name.png"))
    $shown
}
function End($Shown) {
    $Shown.Kill()
    $Shown.WaitForExit()
}

Add-Type -AssemblyName System.Drawing, System.Windows.Forms
$Pictures = (New-Item -ItemType Directory -Force $Pictures).FullName
Check 'nothing is installed before' (-not (Test-Path $folder) -and -not (Test-Path $key) -and -not (Test-Path $settings))
Check 'the setup has the version' ((Get-Item $Setup).VersionInfo.ProductVersion.Trim() -eq $version)
# /NCRC only stands for "no option", which Start-Process does not take.
End (Show $Setup '/NCRC' 'setup' 5)
Check 'the setup asks before it installs' (-not (Test-Path $folder))
Check 'the setup installs' ((Run $Setup '/S') -eq 0)
Check 'the program is the one that was built' (Same)
Check 'the program says its version' ((& $program --version | Out-String).Trim() -eq "Vita Desktop $version")
Check 'the licences are there' (@('LICENSE.txt', 'LICENSE-VITA-PC.txt', 'THIRD-PARTY.txt' | Where-Object { (Get-Item (Join-Path $folder $_)).Length -gt 500 }).Count -eq 3)
Check 'the Start menu entry opens the program' ((New-Object -ComObject WScript.Shell).CreateShortcut($entry).TargetPath -eq $program)
Check 'the program has its icon' ([System.Drawing.Icon]::ExtractAssociatedIcon($program).Width -ge 32)
$listed = Get-ItemProperty $key
Check 'the list of apps has it' ($listed.DisplayName -eq 'Vita Desktop' -and $listed.DisplayVersion -eq $version -and $listed.DisplayIcon -eq $program)

# While it runs, an update must neither end it nor break it.
$app = Show $program '--demo' 'app' 20
Check 'the window stays open' (-not $app.HasExited)
Check 'an update over the running program stops with code 5' ((Run $Setup '/S') -eq 5)
Check 'the running program is still there' (-not $app.HasExited -and (Same))
End (Show $Setup '/NCRC' 'update' 5)
End $app
# The option keeps it from going on in a copy of itself.
End (Show (Join-Path $folder 'Uninstall.exe') "_?=$folder" 'uninstall' 5)

# An older version, as far as an update can tell.
Set-Content $program 'an older program'
Set-ItemProperty $key DisplayVersion '0.0.1'
New-Item -ItemType Directory -Force $settings | Out-Null
Set-Content (Join-Path $settings 'files') 'preview off'
Check 'the update installs' ((Run $Setup '/S') -eq 0)
Check 'the update replaces the program' (Same)
Check 'the update changes the version' ((Get-ItemProperty $key).DisplayVersion -eq $version)
Check 'the update keeps the settings' ((Get-Content (Join-Path $settings 'files')) -eq 'preview off')

# It goes on from a copy of itself, after it has returned.
Start-Process (Join-Path $folder 'Uninstall.exe') -ArgumentList '/S' -Wait
$left = $folder, $entry, $key, $settings, (Join-Path $env:LOCALAPPDATA 'vita-desktop')
for ($i = 0; $i -lt 60 -and ($left | Where-Object { Test-Path $_ }); $i++) { Start-Sleep -Milliseconds 500 }
Check 'nothing is left' (-not ($left | Where-Object { Test-Path $_ }))
