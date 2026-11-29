param(
    [Parameter(Mandatory)]
    [string] $Installer
)

$ErrorActionPreference = 'Stop'
$installDir = Join-Path $env:RUNNER_TEMP 'hub-install-test'
$startMenu = [Environment]::GetFolderPath('Programs', 'DoNotVerify')
$desktop = [Environment]::GetFolderPath('DesktopDirectory', 'DoNotVerify')
$startup = [Environment]::GetFolderPath('Startup', 'DoNotVerify')
$shortcut = 'Hub de periféricos.lnk'
$shell = New-Object -ComObject WScript.Shell
$target = Join-Path $installDir 'HUB.exe'
$uninstaller = Join-Path $installDir 'unins000.exe'

function Install-Hub([string[]] $extraArguments) {
    $arguments = @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/SP-', "/DIR=""$installDir""") + $extraArguments
    $process = Start-Process -FilePath $Installer -ArgumentList $arguments -WindowStyle Hidden -Wait -PassThru
    if ($process.ExitCode -ne 0) { throw "O instalador retornou $($process.ExitCode)." }
    if (!(Test-Path -LiteralPath $target)) { throw 'O executável instalado não foi encontrado.' }
}

function Test-Shortcut([string] $folder, [string] $arguments = '') {
    $path = Join-Path $folder $shortcut
    if (!(Test-Path -LiteralPath $path)) { throw "Atalho ausente em $folder." }
    $link = $shell.CreateShortcut($path)
    if ($link.TargetPath -ne $target -or $link.Arguments -ne $arguments) {
        throw "Atalho incorreto em $folder."
    }
}

function Test-ShortcutRemoved([string] $folder) {
    if (Test-Path -LiteralPath (Join-Path $folder $shortcut)) {
        throw "O atalho ainda está presente em $folder."
    }
}

try {
    Install-Hub @()
    Test-Shortcut $startMenu
    Test-Shortcut $desktop
    Test-Shortcut $startup '--hub'

    Install-Hub @('/TASKS=desktopicon')
    Test-Shortcut $desktop
    Test-ShortcutRemoved $startup
} finally {
    if (Test-Path -LiteralPath $uninstaller) {
        $process = Start-Process -FilePath $uninstaller -ArgumentList '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' -WindowStyle Hidden -Wait -PassThru
        if ($process.ExitCode -ne 0) { throw "O desinstalador retornou $($process.ExitCode)." }
    }
}
Test-ShortcutRemoved $startMenu
Test-ShortcutRemoved $desktop
Test-ShortcutRemoved $startup
if (Test-Path -LiteralPath $target) { throw 'O executável permaneceu após a desinstalação.' }
