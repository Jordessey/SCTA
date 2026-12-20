# Run on a clean Windows CI account. The purge check targets that account's SCTA data.
$ErrorActionPreference = 'Stop'

$setup = (Resolve-Path "$PSScriptRoot/../dist/SCTA-Setup-windows-x64.exe").Path
$installDir = Join-Path $env:RUNNER_TEMP 'SCTA install test'
$settingsPath = Join-Path ([Environment]::GetFolderPath('ApplicationData')) 'SCTA/config/settings.json'
$startShortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'SCTA.lnk'
$desktopShortcut = Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) 'SCTA.lnk'
$uninstallRecord = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{E4BBCE55-7DA8-4E3F-9B52-DD231193AD89}_is1'
$silent = '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART'

function Invoke-PackageOperation($Executable, $Arguments, $LogName, [switch] $ExpectBlocked) {
    $log = Join-Path $env:RUNNER_TEMP "$LogName.log"
    $process = Start-Process $Executable -ArgumentList "$silent $Arguments /LOG=`"$log`"" -Wait -PassThru
    if ($ExpectBlocked) {
        if ($process.ExitCode -eq 0) { throw "$LogName succeeded while SCTA's mutex existed." }
    } elseif ($process.ExitCode -ne 0) {
        if (Test-Path $log) { Get-Content $log -Tail 60 }
        throw "$LogName failed with exit code $($process.ExitCode)."
    }
}

if ((Test-Path $settingsPath) -or (Test-Path $uninstallRecord)) {
    throw 'The SCTA installer smoke test requires a Windows account without SCTA settings or an existing installation.'
}

New-Item -ItemType Directory -Path (Split-Path $settingsPath) -Force | Out-Null
Set-Content $settingsPath 'settings retained by setup'
$destination = "/DIR=`"$installDir`""
Invoke-PackageOperation $setup "$destination /TASKS=desktopicon" 'scta-install'
foreach ($path in @('scta-desktop.exe', 'LICENSE', 'THIRD_PARTY_NOTICES.txt', 'proto/LICENSE', 'proto/NOTICE')) {
    if (!(Test-Path (Join-Path $installDir $path))) { throw "Installed payload is missing $path." }
}
foreach ($path in @($uninstallRecord, $startShortcut, $desktopShortcut)) {
    if (!(Test-Path $path)) { throw "Expected setup to create $path." }
}
$uninstaller = (Get-ChildItem $installDir -Filter 'unins*.exe' -File).FullName

$marker = [System.Threading.Mutex]::new($false, 'Local\SCTA.Running')
try {
    Invoke-PackageOperation $setup $destination 'scta-install-running' -ExpectBlocked
    Invoke-PackageOperation $uninstaller '' 'scta-uninstall-running' -ExpectBlocked
} finally {
    $marker.Dispose()
}

Invoke-PackageOperation $setup '' 'scta-reinstall'
if ((Get-Content $settingsPath) -ne 'settings retained by setup') { throw 'Reinstall changed the saved settings.' }

Invoke-PackageOperation $uninstaller '' 'scta-uninstall'
foreach ($path in @($installDir, $uninstallRecord, $startShortcut, $desktopShortcut)) {
    if (Test-Path $path) { throw "Expected uninstall to remove $path." }
}
if ((Get-Content $settingsPath) -ne 'settings retained by setup') { throw 'Default uninstall changed the saved settings.' }

Invoke-PackageOperation $setup $destination 'scta-install-again'
$uninstaller = (Get-ChildItem $installDir -Filter 'unins*.exe' -File).FullName
Invoke-PackageOperation $uninstaller '/PURGESCTADATA' 'scta-uninstall-and-purge'
if (Test-Path $settingsPath) { throw 'Opt-in uninstall left behind the settings file.' }
