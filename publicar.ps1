# Compila, firma y publica una version de spacedd en GitHub (commit, etiqueta, push y release).
#   powershell -ExecutionPolicy Bypass -File .\publicar.ps1                  # siguiente version
#   powershell -ExecutionPolicy Bypass -File .\publicar.ps1 -Version 0.2.0
#   powershell -ExecutionPolicy Bypass -File .\publicar.ps1 -SoloFirmar      # no toca git ni GitHub
# El certificado y su clave estan en .\secretos, que git ignora. Guarda una copia aparte.
param(
    [ValidatePattern('^(\d+\.\d+\.\d+)?$')]
    [string]$Version,
    # Compila y firma la copia actual, sin publicar.
    [switch]$SoloFirmar
)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

function Write-Step($text) { Write-Host "==> $text" -ForegroundColor Cyan }
function Invoke-Tool([string]$tool) {
    # git y cargo informan por stderr: con la salida redirigida no debe contar como error.
    $ErrorActionPreference = 'Continue'
    & $tool @args
    if ($LASTEXITCODE -ne 0) { throw "Ha fallado: $tool $args" }
}
function Read-Text($file) { [IO.File]::ReadAllText("$PSScriptRoot\$file") }
# Sin BOM, como estaban.
function Save-Text($file, $text) { [IO.File]::WriteAllText("$PSScriptRoot\$file", $text) }

$api = 'https://api.github.com/repos/edgarlopezcalomarde/spacedd'
$pfx = "$PSScriptRoot\secretos\firma.pfx"
$keyFile = "$PSScriptRoot\secretos\firma.clave"
$versionLine = [regex]'(?m)^version = "([^"]+)"'
$thumbprintLine = [regex]"(?m)^\`$firma = '([0-9A-F]*)'"

Invoke-Tool git check-ignore -q secretos/firma.clave

$current = $versionLine.Match((Read-Text 'Cargo.toml')).Groups[1].Value
if (-not $current) { throw 'No se encuentra la version en Cargo.toml.' }

if (-not $SoloFirmar) {
    if ((git branch --show-current) -ne 'main') { throw 'Publica desde la rama main.' }
    if (git status --porcelain) { throw 'Hay cambios sin commit. Haz commit antes de publicar.' }
    Invoke-Tool git fetch --tags origin main
    if ([int](git rev-list --count HEAD..origin/main) -gt 0) { throw 'main va por detras de GitHub: haz git pull.' }

    if (-not $Version) {
        $Version = $current
        if (git tag -l "v$current") {
            $v = [version]$current
            $Version = "$($v.Major).$($v.Minor).$($v.Build + 1)"
        }
    }
    $tag = "v$Version"
    if (git tag -l $tag) { throw "La etiqueta $tag ya existe." }

    # La misma credencial que usa git push; se comprueba antes de tocar nada.
    # Con la consola en UTF-8, PowerShell antepone una marca (BOM) que git no entiende.
    [Console]::InputEncoding = New-Object Text.UTF8Encoding $false
    $credential = "protocol=https`nhost=github.com`n`n" | git credential fill
    $token = ($credential | Where-Object { $_ -like 'password=*' }) -replace '^password='
    if (-not $token) { throw 'git no tiene credenciales de GitHub. Haz un git push a mano una vez y repite.' }
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor 'Tls12'
    $headers = @{ Authorization = "Bearer $token"; Accept = 'application/vnd.github+json'; 'User-Agent' = 'spacedd-publicar' }
    if (-not (Invoke-RestMethod $api -Headers $headers).permissions.push) {
        throw 'La credencial de GitHub no puede escribir en el repositorio.'
    }
}

$pinned = $thumbprintLine.Match((Read-Text 'install.ps1'))
if (-not $pinned.Success) { throw 'No se encuentra la linea $firma en install.ps1.' }
$pinned = $pinned.Groups[1].Value

if (-not (Test-Path $pfx)) {
    # Un certificado nuevo cambia la firma que exige el instalador: nunca sin querer.
    if ($pinned) {
        throw "Falta $pfx. Recupera tu copia, o vacia `$firma en install.ps1 para crear un certificado nuevo."
    }
    Write-Step 'Creando el certificado de firma (autofirmado)'
    New-Item -ItemType Directory -Force (Split-Path $pfx) | Out-Null
    $bytes = New-Object byte[] 24
    [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($bytes)
    $key = [Convert]::ToBase64String($bytes)
    $new = New-SelfSignedCertificate -Type CodeSigningCert -Subject 'CN=spacedd' -KeyAlgorithm RSA -KeyLength 3072 `
        -HashAlgorithm SHA256 -KeyExportPolicy Exportable -NotAfter (Get-Date).AddYears(10) -CertStoreLocation Cert:\CurrentUser\My
    try {
        Export-PfxCertificate $new -FilePath $pfx -Password (ConvertTo-SecureString $key -AsPlainText -Force) | Out-Null
        Save-Text 'secretos\firma.clave' $key
    } finally {
        # Solo queda el archivo: no se deja la clave en el almacen de Windows.
        Remove-Item "Cert:\CurrentUser\My\$($new.Thumbprint)" -DeleteKey
    }
}
if (-not (Test-Path $keyFile)) { throw "Falta $keyFile (la clave del certificado)." }
$certificate = New-Object Security.Cryptography.X509Certificates.X509Certificate2($pfx, (Read-Text 'secretos\firma.clave').Trim())

$committed = $false
$tagPushed = $false
$release = $null
try {
    if (-not $SoloFirmar) {
        Write-Step "Preparando la version $Version"
        Save-Text 'Cargo.toml' $versionLine.Replace((Read-Text 'Cargo.toml'), "version = `"$Version`"", 1)
        Invoke-Tool cargo update --workspace --offline
    }
    Save-Text 'install.ps1' $thumbprintLine.Replace((Read-Text 'install.ps1'), "`$firma = '$($certificate.Thumbprint)'", 1)

    Write-Step 'Compilando'
    # El runtime de C++ va dentro del exe: los equipos que lo descargan pueden no tenerlo.
    $flags = $env:RUSTFLAGS
    $env:RUSTFLAGS = '-C target-feature=+crt-static'
    try {
        Invoke-Tool cargo build --release --locked --target x86_64-pc-windows-msvc --target-dir target\publicar
    } finally {
        $env:RUSTFLAGS = $flags
    }
    $exe = "$PSScriptRoot\target\publicar\x86_64-pc-windows-msvc\release\spacedd.exe"

    Write-Step 'Firmando'
    # El sello de tiempo mantiene valida la firma cuando caduque el certificado.
    $signed = Set-AuthenticodeSignature $exe $certificate -HashAlgorithm SHA256 -TimestampServer 'http://timestamp.digicert.com'
    # UnknownError: firmado, pero con un certificado en el que Windows no confia (el autofirmado).
    if ($signed.SignerCertificate.Thumbprint -ne $certificate.Thumbprint -or $signed.Status -notin 'Valid', 'UnknownError') {
        throw "No se ha podido firmar: $($signed.StatusMessage)"
    }
    if (-not $signed.TimeStamperCertificate) { throw 'La firma ha quedado sin sello de tiempo. Revisa la conexion y repite.' }

    if ($SoloFirmar) {
        Write-Host "Firmado: $exe"
        return
    }

    Write-Step "Subiendo $tag a GitHub"
    Invoke-Tool git add Cargo.toml Cargo.lock install.ps1
    Invoke-Tool git commit --allow-empty -m "Version $Version"
    $committed = $true
    Invoke-Tool git tag -a $tag -m "Version $Version"
    Invoke-Tool git push origin $tag
    $tagPushed = $true
    $body = @{ tag_name = $tag; name = "spacedd $Version"; draft = $true; generate_release_notes = $true } | ConvertTo-Json
    $release = Invoke-RestMethod "$api/releases" -Method Post -Headers $headers -Body $body -ContentType 'application/json'
    $upload = ($release.upload_url -replace '\{.*\}$') + '?name=spacedd.exe'
    Invoke-RestMethod $upload -Method Post -Headers $headers -InFile $exe -ContentType 'application/octet-stream' | Out-Null
    Invoke-RestMethod "$api/releases/$($release.id)" -Method Patch -Headers $headers -Body '{"draft":false}' -ContentType 'application/json' | Out-Null
    # main va al final: el instalador nuevo no se ve hasta que hay un programa que descargar.
    Invoke-Tool git push origin main
    Write-Step "Publicada: $($release.html_url)"
} catch {
    if (-not $SoloFirmar) {
        Write-Warning 'No se ha publicado. Deshaciendo.'
        $ErrorActionPreference = 'Continue'
        # Cada paso por separado: que uno falle no impide los demas ni tapa el error original.
        if ($release) {
            try { Invoke-RestMethod "$api/releases/$($release.id)" -Method Delete -Headers $headers | Out-Null }
            catch { Write-Warning "Borra a mano la release $tag en GitHub." }
        }
        if ($tagPushed) { git push origin --delete $tag }
        if (git tag -l $tag) { git tag -d $tag }
        if ($committed) { git reset --keep HEAD~1 }
        else { git reset -q HEAD -- Cargo.toml Cargo.lock install.ps1; git checkout -q -- Cargo.toml Cargo.lock install.ps1 }
    }
    throw
}
