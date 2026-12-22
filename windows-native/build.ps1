param([switch]$InstallRuntime)
$ErrorActionPreference = 'Stop'
function Copy-WhiccOutput([string]$Source, [string]$Destination) {
    # DirectWrite keeps the private fonts mapped for the life of the app.
    # Unchanged outputs need no write access, even with an active session.
    if ((Test-Path -LiteralPath $Destination -PathType Leaf) -and
        (Get-FileHash -LiteralPath $Source).Hash -eq (Get-FileHash -LiteralPath $Destination).Hash) { return }
    Copy-Item -LiteralPath $Source -Destination $Destination -Force
}
Push-Location $PSScriptRoot
try {
    if ($InstallRuntime) {
        & "$PSScriptRoot/Install-Whicc.ps1" -Runtime -Destination $PSScriptRoot -Cache (Join-Path $PSScriptRoot 'target')
    }
    cargo test --locked --release
    if ($LASTEXITCODE -ne 0) { throw 'Tests failed' }
    cargo build --locked --release
    if ($LASTEXITCODE -ne 0) { throw 'Build failed' }
    New-Item -ItemType Directory -Force -Path dist | Out-Null
    Copy-WhiccOutput target/release/whicc.exe dist/whicc.exe
    New-Item -ItemType Directory -Force -Path dist/assets | Out-Null
    foreach ($asset in Get-ChildItem -LiteralPath assets -File) {
        Copy-WhiccOutput $asset.FullName (Join-Path dist/assets $asset.Name)
    }
    Write-Host "Built $PSScriptRoot\dist\whicc.exe"
} finally {
    Pop-Location
}
