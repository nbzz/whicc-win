[CmdletBinding()]
param([string]$Zip)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (-not $Zip) {
    $Zip = (Get-ChildItem -LiteralPath "$PSScriptRoot/dist" -Filter 'whicc-*-windows-x64.zip' |
        Sort-Object LastWriteTime -Descending | Select-Object -First 1).FullName
}
$Zip = (Resolve-Path -LiteralPath $Zip).Path
$expected = (Get-Content -LiteralPath "$Zip.sha256" -Raw).Split(' ')[0]
if ((Get-FileHash -LiteralPath $Zip -Algorithm SHA256).Hash -ne $expected) {throw 'Archive checksum mismatch'}
Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive = [IO.Compression.ZipFile]::OpenRead($Zip)
try {
    $entries = $archive.Entries
    foreach($e in $entries) {
        if ($e.FullName -match '(^[\\/]|\.\.|:|[\\/](runtime|target|models|\.downloads)[\\/]|\.(gguf|wav|mp4|webm|json|dll|log|srt|csv)$)' -or
            ($e.FullName -match '\.exe$' -and $e.Name -ne 'whicc.exe')) { throw "Unexpected entry: $($e.FullName)" }
    }
    if (@($entries | Where-Object Name -EQ 'whicc.exe').Count -ne 1) {throw 'Expected exactly one application'}
} finally { $archive.Dispose() }
$stage = Join-Path $PSScriptRoot ('target/test-package-' + [guid]::NewGuid().ToString('N'))
[IO.Compression.ZipFile]::ExtractToDirectory($Zip, $stage)
$dir = Join-Path $stage ([IO.Path]::GetFileNameWithoutExtension($Zip))
foreach($rel in 'whicc.exe','assets/NotoSansSC.ttf','licenses/index.txt','LICENSE','README.md','INSTALL.md','THIRD_PARTY.md','Install-Whicc.ps1','terminology.zh.tsv') {
    if ((Get-Item -LiteralPath (Join-Path $dir $rel)).Length -eq 0) { throw "Empty file: $rel" }
}
$previous = $env:WHICC_ROOT
$previousLocal = $env:LOCALAPPDATA
try {
    $env:WHICC_ROOT = $dir
    $env:LOCALAPPDATA = $stage
    $exe = Join-Path $dir 'whicc.exe'
    $result = '{"op":"configure","backend":"Ollama","base":"192.168.1.20:11434","model":"smoke","target":"zh","mode":"Both"}' | & $exe --agent | ConvertFrom-Json
    if (-not $result.ok) {throw 'Agent configure failed'}
    $snapshot = '{"op":"inspect"}' | & $exe --agent | ConvertFrom-Json
    $service = $snapshot.services | Where-Object backend -EQ 'Ollama'
    if ($snapshot.backend -ne 'Ollama' -or $service.profile.base -ne 'http://192.168.1.20:11434/v1' -or $service.profile.model -ne 'smoke') {throw 'Agent settings round trip failed'}
    foreach ($command in 'doctor','window-test') {
        $process = Start-Process -FilePath (Join-Path $dir 'whicc.exe') -WorkingDirectory $dir -ArgumentList "--$command $command.json" -WindowStyle Hidden -PassThru -Wait
        if ($process.ExitCode -ne 0) { throw "$command failed" }
        $report = Get-Content -LiteralPath (Join-Path $dir "$command.json") -Raw -Encoding utf8 | ConvertFrom-Json
        if ($command -eq 'doctor' -and -not $report.fonts) {throw 'Missing fonts'}
        if ($command -eq 'window-test' -and $report.api_forms -lt 14) {throw 'Missing inline provider forms'}
        if ($command -eq 'window-test' -and ($report.toolbar_tips -ne 8 -or $report.pages -ne 8 -or $report.layouts -ne 7 -or $report.article_scroll -ne 'ok' -or $report.language_switch -ne 'ok')) {throw 'UI smoke test failed'}
    }
} finally { $env:WHICC_ROOT = $previous; $env:LOCALAPPDATA = $previousLocal }
Write-Host "Verified $Zip"
