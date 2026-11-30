# Instala o actualiza spacedd para el usuario actual: descarga, compila, copia y arranca.
#   irm https://raw.githubusercontent.com/edgarlopezcalomarde/spacedd/main/install.ps1 | iex
# Desde una copia del proyecto compila esa copia:
#   powershell -ExecutionPolicy Bypass -File .\install.ps1
param(
    [string]$Destino = "$env:LOCALAPPDATA\Programs\spacedd",
    # Arrancar al iniciar sesion en Windows.
    [switch]$ConWindows,
    # Solo compila y copia: no cierra nada, ni crea accesos, ni arranca.
    [switch]$SoloCopiar
)
$ErrorActionPreference = 'Stop'

function Write-Step($text) { Write-Host "==> $text" -ForegroundColor Cyan }

$repository = 'https://github.com/edgarlopezcalomarde/spacedd'

function Install-Package($id, [string[]]$more) {
    if (-not (Get-Command winget -ErrorAction SilentlyContinue)) {
        throw "Falta $id y no se encuentra winget. Instala 'App Installer' desde Microsoft Store y repite."
    }
    Write-Step "Instalando $id (puede tardar y pedir permiso)"
    & winget install --id $id --exact --accept-source-agreements --accept-package-agreements @more
    if ($LASTEXITCODE -ne 0) { throw "winget no pudo instalar $id (error $LASTEXITCODE)." }
}

# El compilador de Rust necesita el enlazador de C++ de Visual Studio.
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$cpp = if (Test-Path $vswhere) {
    & $vswhere -products * -latest -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
}
if (-not $cpp) {
    Install-Package 'Microsoft.VisualStudio.2022.BuildTools' @(
        '--override', '--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended')
}

function Find-Cargo {
    $found = Get-Command cargo -ErrorAction SilentlyContinue
    if ($found) { return $found.Source }
    # Si se acaba de instalar, el PATH de esta ventana no lo incluye.
    $default = "$env:USERPROFILE\.cargo\bin\cargo.exe"
    if (Test-Path $default) { return $default }
}
if (-not (Find-Cargo)) { Install-Package 'Rustlang.Rustup' @() }
$cargo = Find-Cargo
if (-not $cargo) { throw 'No se encuentra cargo. Abre una ventana nueva de PowerShell y repite.' }

if ($PSScriptRoot -and (Test-Path (Join-Path $PSScriptRoot 'Cargo.toml'))) {
    $source = $PSScriptRoot
    # Carpeta propia: asi no choca con un spacedd abierto desde target\release.
    $target = Join-Path $source 'target\install'
} else {
    # Sin copia del proyecto: se descarga. La compilacion se conserva para actualizar antes.
    $work = Join-Path $env:LOCALAPPDATA 'spacedd-build'
    $source = Join-Path $work 'spacedd-main'
    $target = Join-Path $work 'target'
    $zip = Join-Path $work 'spacedd.zip'
    Write-Step "Descargando $repository"
    New-Item -ItemType Directory -Force $work | Out-Null
    $ProgressPreference = 'SilentlyContinue'
    Invoke-WebRequest "$repository/archive/refs/heads/main.zip" -OutFile $zip -UseBasicParsing
    if (Test-Path $source) { Remove-Item $source -Recurse -Force }
    Expand-Archive $zip $work -Force
    Remove-Item $zip
    # El zip trae las fechas de cada cambio, y cargo ignoraria las anteriores a su ultima compilacion.
    $now = Get-Date
    Get-ChildItem $source -Recurse -File | ForEach-Object { $_.LastWriteTime = $now }
}

Write-Step 'Compilando (la primera vez tarda unos minutos)'
& $cargo build --release --locked --manifest-path (Join-Path $source 'Cargo.toml') --target-dir $target
if ($LASTEXITCODE -ne 0) {
    throw "No se ha podido compilar. Si el error menciona la version de Rust, ejecuta 'rustup update' y repite."
}
$new = Join-Path $target 'release\spacedd.exe'
$exe = Join-Path $Destino 'spacedd.exe'

# La anterior solo se cierra cuando la nueva ya compila.
if (-not $SoloCopiar -and (Get-Process spacedd -ErrorAction SilentlyContinue)) {
    Write-Step 'Cerrando spacedd (las ventanas ocultas vuelven a verse)'
    if (Get-CimInstance Win32_Process -Filter "Name='spacedd.exe'" | Where-Object { $_.CommandLine -match ' overlay' }) {
        Start-Process $new -ArgumentList 'overlay' -Wait
    }
    Start-Process $new -ArgumentList 'quit' -Wait
    $end = (Get-Date).AddSeconds(15)
    while ((Get-Process spacedd -ErrorAction SilentlyContinue) -and (Get-Date) -lt $end) { Start-Sleep -Milliseconds 200 }
    if (Get-Process spacedd -ErrorAction SilentlyContinue) {
        throw 'spacedd sigue abierto. Sal desde su icono de la bandeja y repite.'
    }
}

Write-Step "Copiando a $Destino"
New-Item -ItemType Directory -Force $Destino | Out-Null
Copy-Item $new $exe -Force

if ($SoloCopiar) {
    Write-Host "Copiado en $exe"
    return
}

$shell = New-Object -ComObject WScript.Shell
$link = $shell.CreateShortcut((Join-Path ([Environment]::GetFolderPath('Programs')) 'spacedd.lnk'))
$link.TargetPath = $exe
$link.WorkingDirectory = $Destino
$link.Save()

# Si ya arrancaba con Windows desde otra carpeta, pasa a arrancar la instalada.
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
if ($ConWindows -or (Get-ItemProperty $run -Name spacedd -ErrorAction SilentlyContinue)) {
    Set-ItemProperty $run -Name spacedd -Value "`"$exe`""
}

Start-Process $exe
Write-Step 'Listo: spacedd queda en la bandeja. Alt+Shift+Espacio abre las sesiones.'
