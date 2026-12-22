[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Zip,
    [string]$ToolCache = "$PSScriptRoot/target/installer-tools"
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$Zip = (Resolve-Path -LiteralPath $Zip).Path
$base = [IO.Path]::GetFileNameWithoutExtension($Zip)
if ($base -notmatch '^whicc-(\d+\.\d+\.\d+)-windows-x64$') { throw "Unexpected archive name: $base" }
$version = $Matches[1]
if ((Get-FileHash -LiteralPath $Zip).Hash -ne (Get-Content "$Zip.sha256" -Raw).Split(' ')[0]) {
    throw 'Archive checksum mismatch'
}
$work = Join-Path $PSScriptRoot ("target/msi-" + [guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Force -Path $work,$ToolCache
$ToolCache = (Resolve-Path $ToolCache).Path
$output = [IO.Path]::ChangeExtension($Zip, 'msi')
function Expand-WhiccBuildTool($id, $sha256) {
    $pkg = Join-Path $ToolCache "$id.nupkg"
    if (!(Test-Path $pkg) -or (Get-FileHash $pkg).Hash -ne $sha256) {
        Invoke-WebRequest "https://api.nuget.org/v3-flatcontainer/$id/4.0.6/$id.4.0.6.nupkg" -OutFile $pkg
    }
    if ((Get-FileHash $pkg).Hash -ne $sha256) { throw "Invalid WiX package: $id" }
    [IO.Compression.ZipFile]::ExtractToDirectory($pkg, "$work/$id")
}
Expand-WhiccBuildTool wix A94DD42AE1FB56B32DA180E2173CEDA4F0D10B4C8871C5EE59ECB502131A1EB6
Expand-WhiccBuildTool wixtoolset.ui.wixext E92C4DDAC5D17F5360291AB856C676E19FD92AF14DAFFB5D5D4B8E1E9C716B47
[IO.Compression.ZipFile]::ExtractToDirectory($Zip, $work)
$root = Join-Path $work $base
# Use stable per-file HKCU key paths for per-user installation and upgrades.
function Get-WhiccMsiId([string]$path) {
    $hash = [Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes("nbzz/whicc-win/$path"))
    'W' + [Convert]::ToHexString($hash).Substring(0, 32)
}
function Write-WhiccDirectory([string]$dir) {
    foreach ($item in Get-ChildItem -LiteralPath $dir -Force) {
        $rel = [IO.Path]::GetRelativePath($root, $item.FullName)
        $id = Get-WhiccMsiId $rel
        $name = [Security.SecurityElement]::Escape($item.Name)
        if ($item.PSIsContainer) {
            "<Directory Id='$id' Name='$name'>"
            Write-WhiccDirectory $item.FullName
            '</Directory>'
        } else {
            $path = [Security.SecurityElement]::Escape($rel)
            "<Component Id='C$id' Guid='$([guid]::ParseExact($id.Substring(1),"N"))'><File Id='F$id' Source='$base\$path' />"
            "<RegistryValue Root='HKCU' Key='Software\whicc\Installer' Name='$id' Type='integer' Value='1' KeyPath='yes' />"
            if ($rel -eq 'whicc.exe') {
                "<Shortcut Id='WhiccStart' Directory='ProgramMenuFolder' Name='whicc' Target='[#F$id]' WorkingDirectory='INSTALLFOLDER' Icon='WhiccIcon' />"
            }
            '</Component>'
        }
    }
}
Push-Location $work
try {
    $files = (Write-WhiccDirectory $root) -join [Environment]::NewLine
    $license = (Get-Content "$root/LICENSE" -Raw).Replace('\','\\').Replace('{','\{').Replace('}','\}')
    $license = $license -replace '\r?\n','\par ' -replace '[^\x00-\x7F]', { '\u' + [int][char]$_.Value + '?' }
    [IO.File]::WriteAllText("$work/License.rtf", "{\rtf1\ansi\deff0{\fonttbl{\f0 Segoe UI;}}\f0\fs19 $license}")
    $refs = (Get-ChildItem -LiteralPath $root -File -Recurse -Force | ForEach-Object {
        $id = Get-WhiccMsiId ([IO.Path]::GetRelativePath($root, $_.FullName))
        "<ComponentRef Id='C$id' />"
    }) -join [Environment]::NewLine
    @"
<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs" xmlns:ui="http://wixtoolset.org/schemas/v4/wxs/ui">
  <Package Name="whicc" Manufacturer="whicc contributors" Version="$version" Scope="perUser"
           UpgradeCode="5F86369A-695D-45F3-BD4A-61CF82BAEB30" InstallerVersion="500">
    <MajorUpgrade DowngradeErrorMessage="A newer version of whicc is already installed." />
    <MediaTemplate EmbedCab="yes" />
    <Icon Id="WhiccIcon" SourceFile="$base\whicc.exe" />
    <Property Id="ARPPRODUCTICON" Value="WhiccIcon" />
    <Property Id="ARPURLINFOABOUT" Value="https://github.com/nbzz/whicc-win" />
    <ui:WixUI Id="WixUI_InstallDir" InstallDirectory="INSTALLFOLDER" />
    <WixVariable Id="WixUILicenseRtf" Value="License.rtf" />
    <StandardDirectory Id="ProgramMenuFolder" />
    <StandardDirectory Id="LocalAppDataFolder">
      <Directory Id="ProgramsDir" Name="Programs"><Directory Id="INSTALLFOLDER" Name="whicc">
        $files
      </Directory></Directory>
    </StandardDirectory>
    <Feature Id="Complete" Title="whicc" Level="1">
      $refs
    </Feature>
  </Package>
</Wix>
"@ | Set-Content whicc.wxs -Encoding utf8NoBOM
    dotnet --roll-forward Major wix/tools/net6.0/any/wix.dll build whicc.wxs -arch x64 -ext wixtoolset.ui.wixext/wixext4/WixToolset.UI.wixext.dll -pdbtype none -out $output
    if ($LASTEXITCODE) { throw 'MSI compilation failed' }
    # Administrative extraction verifies the cabinet without installing the app.
    $image = Join-Path $work 'image'
    $argsLine = "/a `"$output`" /qn TARGETDIR=`"$image`" /L*v `"$work/extract.log`""
    $proc = Start-Process msiexec.exe -ArgumentList $argsLine -Wait -PassThru -WindowStyle Hidden
    if ($proc.ExitCode -ne 0) { throw "MSI extraction failed ($($proc.ExitCode))" }
    $exe = @(Get-ChildItem $image -Recurse -File -Filter whicc.exe)
    if ($exe.Count -ne 1) { throw 'Expected exactly one whicc.exe' }
    $unpacked = $exe[0].DirectoryName
    $expected = @(Get-ChildItem $root -Recurse -File -Force)
    if ($expected.Count -ne @(Get-ChildItem $unpacked -Recurse -File -Force).Count) {
        throw 'MSI and ZIP file counts differ'
    }
    foreach ($file in $expected) {
        $relative = [IO.Path]::GetRelativePath($root, $file.FullName)
        $installed = Join-Path $unpacked $relative
        if ((Get-FileHash -LiteralPath $file.FullName).Hash -ne (Get-FileHash -LiteralPath $installed).Hash) {
            throw "MSI payload mismatch: $relative"
        }
    }
    Write-Host "Verified $($expected.Count) files in $base.msi"
    $hash = (Get-FileHash $output).Hash.ToLowerInvariant()
    "$hash  $base.msi" | Set-Content "$output.sha256" -Encoding ascii
} finally { Pop-Location }
