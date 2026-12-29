<#
.SYNOPSIS
    Compila Pergamino en modo release y genera el instalador con Inno Setup.

.DESCRIPTION
    La versión se lee de Cargo.toml (única fuente de verdad) y el resultado
    queda en dist\Pergamino-Setup-<versión>.exe.

    Requiere Rust (cargo) e Inno Setup 6 (ISCC.exe). Si ISCC no está en las
    rutas habituales, se puede indicar con -IsccPath.

.PARAMETER SkipBuild
    Omite `cargo build --release` y usa el ejecutable que ya exista en
    target\release\pergamino.exe.

.PARAMETER IsccPath
    Ruta explícita a ISCC.exe (Inno Setup 6).

.EXAMPLE
    pwsh scripts\build-installer.ps1

.EXAMPLE
    pwsh scripts\build-installer.ps1 -SkipBuild
#>
[CmdletBinding()]
param(
    [switch]$SkipBuild,
    [string]$IsccPath = ""
)

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$cargoToml = Join-Path $root 'Cargo.toml'
$iss = Join-Path $root 'installer\pergamino.iss'
$exe = Join-Path $root 'target\release\pergamino.exe'
$outDir = Join-Path $root 'dist'

# Ejecuta un programa nativo y devuelve su código de salida. En Windows
# PowerShell 5.1 cualquier línea de stderr (cargo e ISCC escriben progreso ahí)
# se vuelve un error terminante si $ErrorActionPreference es 'Stop'.
function Invoke-Native {
    param(
        [Parameter(Mandatory = $true)][string]$FilePath,
        [string[]]$Arguments = @()
    )
    $previous = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        & $FilePath @Arguments 2>&1 | ForEach-Object { Write-Host $_ }
        return $LASTEXITCODE
    }
    finally {
        $ErrorActionPreference = $previous
    }
}

# --- Versión desde [package] version de Cargo.toml ---------------------------
$versionMatch = Select-String -Path $cargoToml -Pattern '^\s*version\s*=\s*"([^"]+)"' | Select-Object -First 1
if (-not $versionMatch) {
    throw "No se encontró la versión en $cargoToml"
}
$version = $versionMatch.Matches[0].Groups[1].Value
Write-Host "Pergamino versión $version" -ForegroundColor Cyan

# --- Compilar el ejecutable ---------------------------------------------------
if (-not $SkipBuild) {
    Write-Host "Compilando en modo release (cargo build --release --locked)..." -ForegroundColor Cyan
    Push-Location $root
    try {
        $code = Invoke-Native -FilePath 'cargo' -Arguments @('build', '--release', '--locked')
    }
    finally {
        Pop-Location
    }
    if ($code -ne 0) {
        throw "cargo build --release falló (código $code)"
    }
}

if (-not (Test-Path $exe)) {
    throw "No existe $exe. Ejecutá el script sin -SkipBuild para compilarlo."
}

# --- Localizar ISCC.exe (Inno Setup 6) ----------------------------------------
if (-not $IsccPath) {
    $candidates = @()
    if (${env:ProgramFiles(x86)}) {
        $candidates += (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe')
    }
    if ($env:ProgramFiles) {
        $candidates += (Join-Path $env:ProgramFiles 'Inno Setup 6\ISCC.exe')
    }
    if ($env:LOCALAPPDATA) {
        $candidates += (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe')
    }
    $cmd = Get-Command 'ISCC.exe' -ErrorAction SilentlyContinue
    if ($cmd) {
        $candidates += $cmd.Source
    }
    $IsccPath = $candidates | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
}

if (-not $IsccPath) {
    throw "No se encontró ISCC.exe (Inno Setup 6). Instalalo con: winget install JRSoftware.InnoSetup"
}

# --- Compilar el instalador ---------------------------------------------------
New-Item -ItemType Directory -Force -Path $outDir | Out-Null

Write-Host "Generando el instalador con $IsccPath ..." -ForegroundColor Cyan
$code = Invoke-Native -FilePath $IsccPath -Arguments @($iss)
if ($code -ne 0) {
    throw "ISCC falló (código $code)"
}

$installer = Join-Path $outDir "Pergamino-Setup-$version.exe"
if (-not (Test-Path $installer)) {
    throw "ISCC terminó pero no se generó $installer"
}

$sizeMb = [math]::Round((Get-Item $installer).Length / 1MB, 2)
Write-Host "Instalador listo: $installer ($sizeMb MB)" -ForegroundColor Green
