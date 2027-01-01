# Build into dist/ without installing the app or editing system settings.
[CmdletBinding()] param([ValidateRange(1,16)][int]$Jobs=4,[ValidatePattern('^(?:|v[0-9]+\.[0-9]+\.[0-9]+|dev-[a-zA-Z0-9_-]+)$')][string]$OutputName="")
$ErrorActionPreference='Stop'
$root=(Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Set-Location -LiteralPath $root
if(Test-Path -LiteralPath (Join-Path $root '.toolchain/cargo/bin/cargo.exe')){
  $env:RUSTUP_HOME=Join-Path $root '.toolchain/rustup'
  $env:CARGO_HOME=Join-Path $root '.toolchain/cargo'
  $env:PATH=(Join-Path $env:CARGO_HOME 'bin')+';'+$env:PATH
}
if(-not(Get-Command cargo -ErrorAction SilentlyContinue)){
  $ch=[Environment]::GetEnvironmentVariable('CARGO_HOME','User');$rh=[Environment]::GetEnvironmentVariable('RUSTUP_HOME','User')
  if($ch -and (Test-Path -LiteralPath (Join-Path $ch 'bin/cargo.exe'))){$env:CARGO_HOME=$ch;if($rh){$env:RUSTUP_HOME=$rh};$env:PATH=(Join-Path $ch 'bin')+';'+$env:PATH}
}
if(-not(Get-Command cargo -ErrorAction SilentlyContinue)){throw 'Rust with Cargo and the MSVC C++ toolchain is required.'}
$env:SLINT_STYLE='fluent'
& cargo test --locked --release -p dorelay-core --jobs $Jobs
if($LASTEXITCODE){throw 'Core tests failed.'}
& cargo build --locked --release --workspace --jobs $Jobs
if($LASTEXITCODE){throw 'Release build failed.'}
$ver=[regex]::Match([IO.File]::ReadAllText((Join-Path $root 'Cargo.toml')),'(?m)^version\s*=\s*"([^"]+)"').Groups[1].Value
if(-not $ver){throw 'Cannot determine release version.'}
if(-not $OutputName){$OutputName="v"+$ver}
if($OutputName -notmatch '^dev-' -and $OutputName -ne "v$ver"){throw 'Output version must match Cargo.toml'}
if($OutputName -match '^dev-'){
  $dist=Join-Path $root ("dist/old/"+$OutputName)
} else {
  $dist=Join-Path $root ("dist/"+$OutputName)
}
if(Test-Path -LiteralPath $dist){throw "Output already exists; choose a new development snapshot name: $dist"}
[void][IO.Directory]::CreateDirectory($dist)
foreach($exe in 'dorelay.exe','dorelay-mcp.exe'){Copy-Item -Force -LiteralPath (Join-Path $root "target/release/$exe") -Destination (Join-Path $dist $exe)}
$test=Start-Process -FilePath (Join-Path $dist 'dorelay.exe') -ArgumentList '--self-check' -PassThru -Wait -WindowStyle Hidden
if($test.ExitCode){throw "Desktop smoke check failed: $($test.ExitCode)"}
Copy-Item -Force -LiteralPath (Join-Path $root 'README.md') -Destination $dist
Copy-Item -Force -LiteralPath (Join-Path $root 'README.zh-CN.md') -Destination $dist
Set-Content -Encoding Ascii -LiteralPath (Join-Path $dist 'DoRelay-Demo.cmd') -Value @('@echo off','start "" "%~dp0dorelay.exe" --demo')
if(Test-Path (Join-Path $root 'LICENSES')){Copy-Item -Force -Recurse -LiteralPath (Join-Path $root 'LICENSES') -Destination $dist}
foreach($f in 'LICENSE','LICENSE.md','THIRD_PARTY.md'){Copy-Item -Force -LiteralPath (Join-Path $root $f) -Destination $dist}
Copy-Item -Recurse -LiteralPath (Join-Path $root 'skills') -Destination $dist
if(Get-Command python -ErrorAction SilentlyContinue){& python (Join-Path $root 'scripts/notices.py') $dist; if($LASTEXITCODE){Write-Warning 'Regenerate third party notices before redistribution.'}} else {Write-Warning 'Python is needed to regenerate third-party notices before redistribution.'}
if($OutputName -eq "v$ver"){
  & (Join-Path $PSScriptRoot 'archive-old.ps1') -CurrentVersion $ver
}
Write-Host "Built and checked: $dist"