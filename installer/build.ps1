[CmdletBinding()]
param([string]$NsisCompiler = 'makensis.exe')

$ErrorActionPreference = 'Stop'

function Assert-X64PE([string]$Path) {
    $stream = [IO.File]::OpenRead($Path)
    try {
        $reader = [IO.BinaryReader]::new($stream)
        if ($reader.ReadUInt16() -ne 0x5a4d) { throw "Missing MZ header in $Path" }
        $stream.Position = 0x3c
        $stream.Position = $reader.ReadUInt32()
        if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne 0x8664) {
            throw "The installer requires a Windows x64 binary at $Path"
        }
    } finally {
        $stream.Dispose()
    }
}

$project = Split-Path -Parent $PSScriptRoot
Push-Location -LiteralPath $project
try {
    $metadata = cargo metadata --no-deps --locked --format-version 1
    if ($LASTEXITCODE -ne 0) { throw "cargo metadata failed ($LASTEXITCODE)" }
    $package = $metadata | ConvertFrom-Json
    $version = ($package.packages | Where-Object name -eq 'model-preview').version
    if ($version -notmatch '^\d+\.\d+\.\d+$') { throw "Unsupported package version: $version" }

    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)" }
    cargo build -p model-preview-thumbnail --release --locked
    if ($LASTEXITCODE -ne 0) { throw "Thumbnail DLL build failed ($LASTEXITCODE)" }

    $app = Join-Path $package.target_directory 'release/model-preview.exe'
    $thumbnail = Join-Path $package.target_directory 'release/model_preview_thumbnail.dll'
    Assert-X64PE $app
    Assert-X64PE $thumbnail
    $dist = New-Item -ItemType Directory -Path (Join-Path $project 'dist') -Force
    $setup = Join-Path $dist.FullName "模型快览-Setup-$version-x64.exe"
    $staged = Join-Path $dist.FullName "model-quicklook-setup-$([guid]::NewGuid().ToString('N')).exe"
    try {
        & $NsisCompiler /WX /INPUTCHARSET UTF8 /OUTPUTCHARSET UTF8 "/DAPP_EXE=$app" "/DTHUMB_BINARY=$thumbnail" "/DAPP_VERSION=$version" "/DSETUP_OUTPUT=$staged" (Join-Path $PSScriptRoot 'setup.nsi')
        if ($LASTEXITCODE -ne 0) { throw "NSIS build failed ($LASTEXITCODE)" }
        Move-Item -LiteralPath $staged -Destination $setup -Force
    } finally {
        if (Test-Path -LiteralPath $staged) { Remove-Item -LiteralPath $staged }
    }
    Get-Item -LiteralPath $setup
} finally {
    Pop-Location
}
