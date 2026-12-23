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
        if ($command -eq 'window-test' -and ($report.close_choices -ne 'ok' -or $report.close_hides -ne 'ok' -or $report.toolbar_tips -ne 8 -or $report.pages -ne 8 -or $report.layouts -ne 7 -or $report.disabled_app_hover -ne 'ok' -or $report.article_scroll -ne 'ok' -or $report.center_history -ne 'ok' -or $report.mode_feedback -ne 'ok' -or $report.language_switch -ne 'ok')) {throw 'UI smoke test failed'}
    }
    # Offline installer checks. The empty runtime marker skips all network access.
    & {
        $fixture = Join-Path $stage 'fixture'
        $null = New-Item -ItemType Directory -Path "$fixture/runtime/nemo/bin"
        [IO.File]::WriteAllText("$fixture/runtime/nemo/bin/nemo_speech_asr_c.dll",'')
        . "$dir/Install-Whicc.ps1" -Runtime -Destination $fixture -Source Mirror
        $urls = @(Get-WhiccSources 'vendor/model' 'rev' 'name.gguf')
        if ($urls.Count -ne 2 -or $urls[0] -ne 'https://hf-mirror.com/vendor/model/resolve/rev/name.gguf' -or
            $urls[1] -ne 'https://huggingface.co/vendor/model/resolve/rev/name.gguf') { throw 'Unexpected mirror fallback' }
        $Source = 'Official'
        if (@(Get-WhiccSources 'vendor/model' 'rev' 'name.gguf').Count -ne 1) { throw 'Unexpected mirror' }
        $Source = 'Auto'
        $MirrorUrl = 'https://example.org/hf/'
        if (@(Get-WhiccSources 'vendor/model' 'rev' 'name.gguf')[0] -ne 'https://example.org/hf/vendor/model/resolve/rev/name.gguf') { throw 'Custom source ignored' }
        $bad = Join-Path $fixture 'bad.gguf'
        [IO.File]::WriteAllText($bad,'invalid')
        try {
            Get-WhiccDownload @() $bad ('0' * 64)
            throw 'Accepted corrupt model'
        } catch {
            if ($_.Exception.Message -notlike 'SHA-256 mismatch*') { throw }
        }
    }
    $custom = Join-Path $stage 'custom models'
    $null = New-Item -ItemType Directory -Path $custom
    [IO.File]::WriteAllText("$dir/model-dir.txt",$custom)
    $asr = Join-Path $custom 'nemotron-3.5-asr-streaming-0.6b.q8_0.gguf'
    $mt = Join-Path $custom 'Hy-MT3-7B-Q8_0.gguf'
    [IO.File]::WriteAllText($asr,'fixture')
    [IO.File]::WriteAllText($mt,'fixture')
    $snapshot = '{"op":"inspect"}' | & $exe --agent | ConvertFrom-Json
    if ($snapshot.asr -ne $asr -or $snapshot.weights -ne $mt) { throw 'Custom model directory ignored' }
} finally { $env:WHICC_ROOT = $previous; $env:LOCALAPPDATA = $previousLocal }
Write-Host "Verified $Zip"
