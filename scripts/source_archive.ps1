# Produce corresponding source from a CLEAN, committed tag (no working-tree data).
[CmdletBinding()] param([string]$OutputDir='')
$ErrorActionPreference='Stop'
$root=(Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Set-Location -LiteralPath $root
$version=[regex]::Match([IO.File]::ReadAllText((Join-Path $root 'Cargo.toml')),'(?m)^version\s*=\s*"([^"]+)"').Groups[1].Value
if(!$version){throw 'Missing version'}
if(!$OutputDir){$OutputDir=Join-Path $root "dist/packages-v$version"}
$OutputDir=(Resolve-Path -LiteralPath $OutputDir).Path
if(!$OutputDir.StartsWith((Join-Path $root 'dist')+[IO.Path]::DirectorySeparatorChar,[StringComparison]::OrdinalIgnoreCase)){throw 'Output must be inside dist'}
if(git status --porcelain){throw 'Source archive requires a clean committed checkout'}
$prefix="DoRelay-v$version-corresponding-source"
$work=Join-Path $root "dist/source-work-v$version"
if(Test-Path $work){throw 'Source work directory exists; use a fresh checkout'}
New-Item -ItemType Directory -Path $work | Out-Null
$gitZip=Join-Path $work 'tracked.zip'
git archive --format=zip --output=$gitZip HEAD
if($LASTEXITCODE){throw 'git archive failed'}
$source=Join-Path $work $prefix
Expand-Archive -LiteralPath $gitZip -DestinationPath $source
$vendor=Join-Path $source 'vendor'
& cargo vendor --locked --versioned-dirs $vendor | Out-Null
if($LASTEXITCODE){throw 'Cargo vendor failed'}
$conf=Join-Path $source '.cargo'
New-Item -ItemType Directory -Force -Path $conf | Out-Null
@'
[source.crates-io]
replace-with = "vendored-sources"
[source.vendored-sources]
directory = "vendor"
'@ | Set-Content -Encoding ascii -LiteralPath (Join-Path $conf 'config.toml')
$asset=Join-Path $OutputDir "$prefix.zip"
if(Test-Path $asset){throw 'Source asset exists'}
# Python's ZipFile includes hidden files and supports Zip64.
& python -c "from pathlib import Path; import sys,zipfile; src=Path(sys.argv[1]); dst=Path(sys.argv[2]); z=zipfile.ZipFile(dst,'w',zipfile.ZIP_DEFLATED,compresslevel=5,strict_timestamps=False); [z.write(f,src.name+'/'+f.relative_to(src).as_posix()) for f in src.rglob('*') if f.is_file()];z.close(); z=zipfile.ZipFile(dst);assert z.testzip() is None; print(len(z.namelist()),'source entries verified')" $source $asset
if($LASTEXITCODE){throw 'Source archive failed'}
$hash=(Get-FileHash -LiteralPath $asset -Algorithm SHA256).Hash.ToLowerInvariant()
Add-Content -Encoding ascii -LiteralPath (Join-Path $OutputDir 'SHA256SUMS.txt') -Value "$hash  $prefix.zip"
Write-Host "Corresponding source: $asset"
