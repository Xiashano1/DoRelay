# Package a tested Windows build. No software is installed on this machine.
[CmdletBinding()]
param(
  [string]$BuildDir = '',
  [string]$WixBin = '',
  [switch]$SkipMsiExtraction
)
$ErrorActionPreference='Stop'
$root=(Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Set-Location -LiteralPath $root
$version=[regex]::Match([IO.File]::ReadAllText((Join-Path $root 'Cargo.toml')),'(?m)^version\s*=\s*"([^"]+)"').Groups[1].Value
if(!$version){throw 'Missing version'}
if(!$BuildDir){$BuildDir="dist/v$version"}
if(!$WixBin){
  $cache=Join-Path $root '.toolchain/wix3141'
  $WixBin=Join-Path $cache 'bin'
  $archive=Join-Path $cache 'wix314-binaries.zip'
  New-Item -ItemType Directory -Force -Path $cache | Out-Null
  if(!(Test-Path -LiteralPath $archive)){
    Invoke-WebRequest -Uri 'https://github.com/wixtoolset/wix3/releases/download/wix3141rtm/wix314-binaries.zip' -OutFile $archive
  }
  if((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant() -ne '6ac824e1642d6f7277d0ed7ea09411a508f6116ba6fae0aa5f2c7daa2ff43d31'){throw 'WiX SHA256 mismatch'}
  if(!(Test-Path -LiteralPath (Join-Path $WixBin 'candle.exe'))){
    Expand-Archive -LiteralPath $archive -DestinationPath $WixBin
  }
}
$BuildDir=(Resolve-Path -LiteralPath $BuildDir).Path
$WixBin=(Resolve-Path -LiteralPath $WixBin).Path
$argsList=@((Join-Path $root 'scripts/package_release.py'),$BuildDir,$WixBin)
if($SkipMsiExtraction){$argsList+='--skip-msi-extraction'}
& python @argsList
if($LASTEXITCODE){throw 'Package build or verification failed'}
