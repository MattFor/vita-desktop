# Installs the app with winget and with Scoop from the manifests in packaging/, with the files of DIST in place of those
# of a release. For the CI only: it installs Scoop.
#
#   packaging/windows/test-stores.ps1 DIST
param([Parameter(Mandatory = $true)][string]$Dist)
$ErrorActionPreference = 'Stop'

$packaging = Split-Path $PSScriptRoot
$Dist = (Resolve-Path $Dist).Path
$version = (Select-String -Path (Join-Path $packaging '..\Cargo.toml') -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$work = (New-Item -ItemType Directory (Join-Path $env:RUNNER_TEMP 'stores\winget')).Parent.FullName
$entries = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'

function Check([string]$What, [bool]$Holds) {
    if (-not $Holds) { throw "failed: $What" }
    Write-Output "ok: $What"
}
function Fill([string]$Template, [string]$File, [string]$To) {
    $text = (Get-Content -Raw $Template).Replace('@SHA256@', (Get-FileHash (Join-Path $Dist $File)).Hash)
    $text = $text.Replace('https://github.com/MattFor/vita-desktop/releases/download/v@VERSION@/', 'http://127.0.0.1:8123/')
    Set-Content $To $text.Replace('@VERSION@', $version)
}

$server = Start-Process python -ArgumentList '-m http.server 8123 --bind 127.0.0.1' -WorkingDirectory $Dist -PassThru -WindowStyle Hidden
try {
    foreach ($file in Get-ChildItem (Join-Path $packaging 'winget\*.yaml')) {
        Fill $file.FullName 'vita-desktop-windows-setup.exe' (Join-Path $work "winget\$($file.Name)")
    }
    # Its exit code is not 0 for a warning, and the winget of the CI warns about the header that winget-pkgs asks for.
    $said = winget validate --manifest "$work\winget" | Out-String
    Write-Output $said
    Check 'winget takes the manifest' ($said -match 'Manifest validation succeeded')
    winget settings --enable LocalManifestFiles
    # winget trusts the files of its own source, but marks those of a manifest from a folder as downloaded. Windows then
    # asks before it starts a program without a signature, and nobody answers. So this computer counts as a trusted site.
    foreach ($map in 'Ranges', 'EscRanges') {
        $range = New-Item -Force "HKCU:\Software\Microsoft\Windows\CurrentVersion\Internet Settings\ZoneMap\$map\Range1"
        $range | Set-ItemProperty -Name ':Range' -Value '127.0.0.1'
        $range | Set-ItemProperty -Name 'http' -Value 2
    }
    $install = Start-Process winget -PassThru -ArgumentList "install --manifest `"$work\winget`" --silent --disable-interactivity --accept-package-agreements --accept-source-agreements"
    if (-not $install.WaitForExit(120000)) {
        Add-Type -AssemblyName System.Drawing, System.Windows.Forms
        $image = New-Object System.Drawing.Bitmap 1024, 768
        [System.Drawing.Graphics]::FromImage($image).CopyFromScreen(0, 0, 0, 0, $image.Size)
        $image.Save("$env:RUNNER_TEMP\winget.png")
        throw 'failed: winget waits for something'
    }
    Check 'winget installs' ($install.ExitCode -eq 0 -and (Test-Path "$entries\Vita Desktop.lnk"))
    winget uninstall --name 'Vita Desktop' --exact --silent --disable-interactivity --accept-source-agreements
    Check 'winget uninstalls' ($LASTEXITCODE -eq 0)
    for ($i = 0; $i -lt 60 -and (Test-Path "$entries\Vita Desktop.lnk"); $i++) { Start-Sleep -Milliseconds 500 }
    Check 'winget leaves nothing' (-not (Test-Path "$entries\Vita Desktop.lnk") -and -not (Test-Path "$env:LOCALAPPDATA\Programs\Vita Desktop"))

    Fill (Join-Path $packaging 'scoop\vita-desktop.json') 'vita-desktop-windows-x86_64.exe' "$work\vita-desktop.json"
    Invoke-RestMethod https://get.scoop.sh -OutFile "$work\scoop.ps1"
    & "$work\scoop.ps1" -RunAsAdmin
    $env:PATH = "$HOME\scoop\shims;$env:PATH"
    scoop install "$work\vita-desktop.json"
    Check 'Scoop installs' ((& "$HOME\scoop\apps\vita-desktop\current\vita-desktop.exe" --version | Out-String).Trim() -eq "Vita Desktop $version")
    Check 'Scoop adds the Start menu entry' (Test-Path "$entries\Scoop Apps\Vita Desktop.lnk")
    scoop uninstall vita-desktop
    Check 'Scoop leaves nothing' (-not (Test-Path "$entries\Scoop Apps\Vita Desktop.lnk") -and -not (Test-Path "$HOME\scoop\apps\vita-desktop"))
} finally {
    $server.Kill()
}
