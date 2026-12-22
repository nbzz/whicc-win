[CmdletBinding()]
param(
    [switch]$Runtime,
    [switch]$Llama,
    [switch]$AsrModel,
    [ValidateSet('7B','1.8B')][string]$TranslationModel,
    [string]$Destination = $PSScriptRoot,
    [string]$Cache,
    [string]$ModelDir,
    [ValidateSet('Auto','Mirror','Official')][string]$Source = 'Auto',
    [string]$MirrorUrl
)
# Explicit downloads only. Do not modify PATH, drivers, system folders or user profiles.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (-not ($Runtime -or $Llama -or $AsrModel -or $TranslationModel)) {
    throw 'Choose -Runtime, -Llama, -AsrModel and/or -TranslationModel 7B or 1.8B. Read INSTALL.md for sizes and licenses.'
}
$root = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destination)
if ($MirrorUrl -and $Source -eq 'Official') { throw 'Choose Auto or Mirror with MirrorUrl.' }
if ($MirrorUrl) {
    $uri = [uri]$MirrorUrl
    if (!$uri.IsAbsoluteUri -or $uri.Scheme -ne 'https' -or !$uri.Host -or $uri.UserInfo -or $uri.Query -or $uri.Fragment) {
        throw 'MirrorUrl must be an HTTPS base URL without credentials, query or fragment.'
    }
}
$pointer = Join-Path $root 'model-dir.txt'
$saveDir = [bool]$ModelDir
if (!$ModelDir -and (Test-Path -LiteralPath $pointer -PathType Leaf)) {
    $ModelDir = [IO.File]::ReadAllText($pointer).Trim()
    if ($ModelDir -notmatch '^[A-Za-z]:[\\/]') { throw 'Invalid model-dir.txt. Pass -ModelDir with a local path.' }
}
if (!$ModelDir) { $ModelDir = Join-Path $root 'models' }
$ModelDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($ModelDir)
if ($ModelDir -notmatch '^[A-Za-z]:[\\/]') { throw 'Use a local drive for -ModelDir.' }
if (-not $Cache) { $Cache = Join-Path $root '.downloads' }
$Cache = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Cache)
$null = New-Item -ItemType Directory -Path $Cache -Force

function Confirm-WhiccHash([string]$File, [string]$Sha) {
    if ((Get-FileHash -LiteralPath $File -Algorithm SHA256).Hash -ne $Sha) {
        throw "SHA-256 mismatch. No installation was performed for $File. Inspect or replace the cached file and retry."
    }
}
function Get-WhiccDownload([string[]]$Urls,[string]$File,[string]$Sha) {
    if (Test-Path -LiteralPath $File -PathType Leaf) {
        Confirm-WhiccHash $File $Sha
        return
    }
    $download = "$File.partial"
    $curl = Join-Path $env:SystemRoot 'System32\curl.exe'
    foreach ($url in $Urls) {
        $hostName = ([uri]$url).Host
        for ($attempt = 1; $attempt -le 2; $attempt++) {
            $offset = 0
            if (Test-Path -LiteralPath $download) {
                $partial = Get-Item -LiteralPath $download
                if ($partial.LinkType -or $partial.PSIsContainer) { throw "Unsafe partial file: $download" }
                $offset = $partial.Length
            }
            Write-Host "Downloading $(Split-Path $File -Leaf) from $hostName at byte $offset"
            & $curl --disable --fail --silent --show-error --location --proto '=https' --proto-redir '=https' --connect-timeout 15 --speed-limit 8192 --speed-time 45 --continue-at - --output $download -- $url
            $code = $LASTEXITCODE
            if ($code -eq 0 -or ($offset -and $code -eq 33)) {
                if ((Get-FileHash -LiteralPath $download -Algorithm SHA256).Hash -eq $Sha) {
                    Move-Item -LiteralPath $download -Destination $File
                    return
                }
                if ($code -eq 33 -and $Urls.Count -gt 1 -and $url -ne $Urls[-1]) { break }
                # Never append to a corrupt prefix or publish an unverified response.
                Write-Warning "Invalid data or unsupported range from $hostName. Restarting cleanly."
                Remove-Item -LiteralPath $download -Force
                if (!$offset) { break }
            } elseif ($code -eq 22 -or ($Urls.Count -gt 1 -and $url -ne $Urls[-1])) {
                break
            }
        }
        Write-Warning "Could not finish download from $hostName (curl $code)."
    }
    throw "Download failed for $File. Rerun the same command to resume any retained .partial file."
}

function Get-WhiccSources([string]$Repo, [string]$Revision, [string]$File) {
    $path = "$Repo/resolve/$Revision/$File"
    $official = "https://huggingface.co/$path"
    $mirror = "https://hf-mirror.com/$path"
    if ($MirrorUrl) { "$($MirrorUrl.TrimEnd('/'))/$path" }
    $domestic = (Get-Culture).Name -eq 'zh-CN' -or (Get-UICulture).Name -eq 'zh-CN' -or
        [Globalization.RegionInfo]::CurrentRegion.TwoLetterISORegionName -eq 'CN'
    switch ($Source) {
        'Official' { $official }
        'Mirror'   { $mirror; $official }
        'Auto'     { if ($domestic) { $mirror; $official } else { $official; $mirror } }
    }
}
function Install-WhiccRuntime([string]$Name,[string]$Entry,[array]$Archives) {
    $parent = Join-Path $root 'runtime'
    $dir = Join-Path $parent $Name
    if (Test-Path -LiteralPath (Join-Path $dir $Entry) -PathType Leaf) {
        Write-Host "Keeping installed runtime at $dir"
        return
    }
    if (Test-Path -LiteralPath $dir) {throw "Incomplete runtime at $dir. Move it aside and retry."}
    foreach ($item in $Archives) {
        Get-WhiccDownload $item.url (Join-Path $Cache $item.file) $item.sha
    }
    $stage = Join-Path $parent ([Guid]::NewGuid().ToString('N'))
    $null = New-Item -ItemType Directory -Path $stage -Force
    foreach ($item in $Archives) {
        $zip = Join-Path $Cache $item.file
        Expand-Archive -LiteralPath $zip -DestinationPath $stage -Force
    }
    $tree = $stage
    if ($Name -eq 'nemo') { $tree = Join-Path $stage 'nemo-speech-0.3.1-windows-x86_64-cuda' }
    if (-not (Test-Path -LiteralPath (Join-Path $tree $Entry) -PathType Leaf)) { throw "Expected $Entry in $tree" }
    Move-Item -LiteralPath $tree -Destination $dir
    if ([IO.Directory]::Exists($stage)) { [IO.Directory]::Delete($stage) }
    Write-Host "Installed $Name in $dir"
}
function Install-WhiccModel([string]$Repo,[string]$Revision,[string]$File,[string]$Sha) {
    $dir = $ModelDir
    $null = New-Item -ItemType Directory -Path $dir -Force
    $sources = @(Get-WhiccSources $Repo $Revision $File | Select-Object -Unique)
    Get-WhiccDownload $sources (Join-Path $dir $File) $Sha
    Write-Host "Verified $File"
}
if ($Runtime) {
    Install-WhiccRuntime 'nemo' 'bin\nemo_speech_asr_c.dll' @(
        @{file='nemo-cuda.zip';url='https://github.com/NVIDIA/NeMo-Speech.cpp/releases/download/v0.3.1/nemo-speech-0.3.1-windows-x86_64-cuda.zip';sha='BB10EC6DC4BBC0B385A3A8C104EC85E64453A66B55ED1B7634FB978EA3844279'}
    )
}
if ($Llama) {
    $url = 'https://github.com/ggml-org/llama.cpp/releases/download/b13581'
    Install-WhiccRuntime 'llama' 'llama-server.exe' @(
        @{file='llama-b13581-bin-win-cuda-13.5-x64.zip';url="$url/llama-b13581-bin-win-cuda-13.5-x64.zip";sha='aa26af619f0ee6e69438adec992caf51387e1fb4a6e2c74306216263ffce6324'},
        @{file='cudart-b13581-bin-win-cuda-13.5-x64.zip';url="$url/cudart-llama-bin-win-cuda-13.5-x64.zip";sha='c2bf4cc202bfbaaa7a0b75f5082457c3811326947bb216059b72839d844e9cba'}
    )
}
if ($AsrModel) {
    Install-WhiccModel 'nvidia/nemotron-3.5-asr-streaming-0.6b' '1c8deaecc64b91f034d73e08dd8b64625eb3395d' 'nemotron-3.5-asr-streaming-0.6b.q8_0.gguf' 'a5c435f294eea8f88ce68dd27b8c3bfea7f777cb2fbba04fcd30eaa555f429ae'
}
if ($TranslationModel -eq '7B') {
    Install-WhiccModel 'tencent/Hy-MT3-7B-GGUF' '4447cb3fa166b0a9b7219fe942a7fa979ac46423' 'Hy-MT3-7B-Q8_0.gguf' 'f116ef733c802630375183ba5f6c8f92506f2d354ed708f5b2b9efb7cf621849'
}
if ($TranslationModel -eq '1.8B') {
    Install-WhiccModel 'tencent/Hy-MT3-1.8B-GGUF' '02969629feae5b30a9c084179517a5de188f8862' 'Hy-MT3-1.8B-Q8_0.gguf' '03e246991a57d31fe01ac203331e032eabd327ffd0098e570411b811f6119af8'
}

if ($saveDir -and ($AsrModel -or $TranslationModel)) {
    $temp = Join-Path $root ([Guid]::NewGuid().ToString('N') + '.tmp')
    [IO.File]::WriteAllText($temp, $ModelDir)
    if ([IO.File]::Exists($pointer)) {
        [IO.File]::Replace($temp, $pointer, [System.Management.Automation.Language.NullString]::Value)
    } else {
        [IO.File]::Move($temp, $pointer)
    }
    Write-Host "Model directory: $ModelDir"
}
