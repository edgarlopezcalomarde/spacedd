# Instala o actualiza spacedd para el usuario actual: descarga el programa firmado, lo copia y arranca.
#   irm https://raw.githubusercontent.com/edgarlopezcalomarde/spacedd/main/install.ps1 | iex
# Desde una copia del proyecto compila esa copia:
#   powershell -ExecutionPolicy Bypass -File .\install.ps1
param(
    [string]$Destino = "$env:LOCALAPPDATA\Programs\spacedd",
    # Arrancar al iniciar sesion en Windows.
    [switch]$ConWindows,
    # Solo deja el programa en la carpeta: no cierra nada, ni crea accesos, ni arranca.
    [switch]$SoloCopiar
)
$ErrorActionPreference = 'Stop'

function Write-Step($text) { Write-Host "==> $text" -ForegroundColor Cyan }

$repository = 'https://github.com/edgarlopezcalomarde/spacedd'
# Huella del certificado con el que se firman las versiones. La escribe publicar.ps1.
$firma = 'F67ABA8E811FB96A171083E636F9FDD018FA897D'

function Install-Package($id, [string[]]$more) {
    if (-not (Get-Command winget -ErrorAction SilentlyContinue)) {
        throw "Falta $id y no se encuentra winget. Instala 'App Installer' desde Microsoft Store y repite."
    }
    Write-Step "Instalando $id (puede tardar y pedir permiso)"
    & winget install --id $id --exact --accept-source-agreements --accept-package-agreements @more
    if ($LASTEXITCODE -ne 0) { throw "winget no pudo instalar $id (error $LASTEXITCODE)." }
}

function Find-Cargo {
    $found = Get-Command cargo -ErrorAction SilentlyContinue
    if ($found) { return $found.Source }
    # Si se acaba de instalar, el PATH de esta ventana no lo incluye.
    $default = "$env:USERPROFILE\.cargo\bin\cargo.exe"
    if (Test-Path $default) { return $default }
}

$download = $null
if ($PSScriptRoot -and (Test-Path (Join-Path $PSScriptRoot 'Cargo.toml'))) {
    # El compilador de Rust necesita el enlazador de C++ de Visual Studio.
    $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    $cpp = if (Test-Path $vswhere) {
        & $vswhere -products * -latest -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    }
    if (-not $cpp) {
        Install-Package 'Microsoft.VisualStudio.2022.BuildTools' @(
            '--override', '--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended')
    }
    if (-not (Find-Cargo)) { Install-Package 'Rustlang.Rustup' @() }
    $cargo = Find-Cargo
    if (-not $cargo) { throw 'No se encuentra cargo. Abre una ventana nueva de PowerShell y repite.' }

    # Carpeta propia: asi no choca con un spacedd abierto desde target\release.
    $target = Join-Path $PSScriptRoot 'target\install'
    Write-Step 'Compilando (la primera vez tarda unos minutos)'
    & $cargo build --release --locked --manifest-path (Join-Path $PSScriptRoot 'Cargo.toml') --target-dir $target
    if ($LASTEXITCODE -ne 0) {
        throw "No se ha podido compilar. Si el error menciona la version de Rust, ejecuta 'rustup update' y repite."
    }
    $new = Join-Path $target 'release\spacedd.exe'
} else {
    # Sin copia del proyecto: se descarga la ultima version publicada.
    $download = Join-Path $env:TEMP "spacedd-$([guid]::NewGuid())"
    New-Item -ItemType Directory $download | Out-Null
    $new = Join-Path $download 'spacedd.exe'
    Write-Step "Descargando la ultima version de $repository"
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor 'Tls12'
    $ProgressPreference = 'SilentlyContinue'
    Invoke-WebRequest "$repository/releases/latest/download/spacedd.exe" -OutFile $new -UseBasicParsing
    # Nada se ejecuta sin la firma esperada y el contenido intacto.
    $signature = Get-AuthenticodeSignature $new
    if (-not $firma -or $signature.SignerCertificate.Thumbprint -ne $firma -or
        $signature.Status -notin 'Valid', 'UnknownError') {
        Remove-Item $download -Recurse -Force
        throw 'La firma del programa descargado no es la esperada. No se ha instalado nada.'
    }
}
$exe = Join-Path $Destino 'spacedd.exe'

# La anterior solo se cierra cuando la nueva ya esta lista.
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
if ($download) { Remove-Item $download -Recurse -Force }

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
