[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
Push-Location $PSScriptRoot
try {
    & "$PSScriptRoot/build.ps1"
    $meta = cargo metadata --locked --offline --filter-platform x86_64-pc-windows-msvc --format-version 1 | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) {throw 'Cannot resolve the locked dependency list'}
    $version = ($meta.packages | Where-Object name -EQ 'whicc').version
    $base = "whicc-$version-windows-x64"
    $stage = Join-Path $PSScriptRoot ('target/package-' + [guid]::NewGuid().ToString('N'))
    $app = Join-Path $stage $base
    $licenses = Join-Path $app 'licenses'
    $fonts = Join-Path $app 'assets'
    $null = New-Item -ItemType Directory -Path $app,$fonts,$licenses -Force
    Copy-Item -LiteralPath 'dist/whicc.exe','Install-Whicc.ps1','INSTALL.md','THIRD_PARTY.md','../LICENSE','examples/terminology.zh.tsv' -Destination $app
    # Ship the quick start and controls without source-tree-only links.
    $guide = (Get-Content -LiteralPath 'README.md' -Encoding utf8 -Raw) -split '(?m)^## ', 3
    $intro = $guide[0] -replace '(?m)^.*BENCHMARKS[.]md.*$',''
    $usage = ($guide[2] -split '(?m)^## ', 2)[0]
    [IO.File]::WriteAllText((Join-Path $app 'README.md'), ($intro + '## ' + $guide[1] + '## ' + $usage))
    foreach ($file in 'NotoSansSC.ttf','Inter.ttf','MaterialIcons-Regular.ttf','fa-solid-900.ttf','LICENSE-NotoSansSC.txt','LICENSE-Inter.txt','LICENSE-Material.txt','LICENSE-FontAwesome.txt') {
        Copy-Item -LiteralPath (Join-Path 'assets' $file) -Destination $fonts
    }
    $list = foreach ($crate in $meta.packages | Sort-Object name,version) {
        if ($crate.name -eq 'whicc') {continue}
        $id = "$($crate.name)-$($crate.version)"
        $notices = @(Get-ChildItem -LiteralPath (Split-Path -Parent $crate.manifest_path) -File |
            Where-Object Name -Match '^(licen[sc]e|notice|copying|copyright|unlicense)')
        if ($notices.Count -eq 0) {throw "Missing notices for $id"}
        $dir = Join-Path $licenses $id
        $null = New-Item -ItemType Directory -Path $dir
        foreach ($notice in $notices) {
            Copy-Item -LiteralPath $notice.FullName -Destination $dir
        }
        "$id   $($crate.license)   https://crates.io/crates/$($crate.name)/$($crate.version)"
    }
    $list | Set-Content -LiteralPath (Join-Path $licenses 'index.txt') -Encoding utf8
    $zip = Join-Path $stage "$base.zip"
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Compression.ZipFile]::CreateFromDirectory($app,$zip,[IO.Compression.CompressionLevel]::Optimal,$true)
    $hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  $base.zip" | Set-Content -LiteralPath "$zip.sha256" -Encoding ascii
    Copy-Item -LiteralPath $zip,"$zip.sha256" -Destination 'dist' -Force
    Write-Host "Package $PSScriptRoot\dist\$base.zip"
    Write-Host "SHA-256 $hash"
} finally {
    Pop-Location
}
