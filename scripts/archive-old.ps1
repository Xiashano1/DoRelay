# Archive superseded build artifacts only, after the current build has passed its checks.
[CmdletBinding()] param([Parameter(Mandatory=$true)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$CurrentVersion)
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$expected=[IO.Path]::GetFullPath((Join-Path $root 'dist'))
$dist=(Resolve-Path -LiteralPath $expected).Path
if($dist -ne $expected -or ((Get-Item -LiteralPath $dist).Attributes -band [IO.FileAttributes]::ReparsePoint)){throw 'Unsafe dist path'}
$current=Join-Path $dist "v$CurrentVersion"
if(!(Test-Path -LiteralPath (Join-Path $current 'dorelay.exe')) -or !(Test-Path -LiteralPath (Join-Path $current 'dorelay-mcp.exe'))){throw 'Current verified build missing'}
$old=Join-Path $dist 'old'
[void][IO.Directory]::CreateDirectory($old)
if((Resolve-Path -LiteralPath $old).Path -ne $old -or ((Get-Item -LiteralPath $old).Attributes -band [IO.FileAttributes]::ReparsePoint)){throw 'Unsafe archive path'}
$plan=@()
foreach($entry in (Get-ChildItem -LiteralPath $dist -Directory -Force)){
  $archive=$entry.Name -match '^dev-[a-zA-Z0-9_-]+$'
  if($entry.Name -match '^(?:v|packages-v|package-work-v|source-work-v)(\d+\.\d+\.\d+)(?:-[a-zA-Z0-9_-]+)?$'){
    $archive=([version]$Matches[1] -lt [version]$CurrentVersion)
  }
  if(!$archive){continue}
  $source=(Resolve-Path -LiteralPath $entry.FullName).Path
  if((Split-Path -Parent $source) -ne $dist -or ($entry.Attributes -band [IO.FileAttributes]::ReparsePoint)){throw "Unsafe archive source: $source"}
  $target=Join-Path $old $entry.Name
  if(Test-Path -LiteralPath $target){
    $target=Join-Path $old ($entry.Name+'-'+[Guid]::NewGuid().ToString('N').Substring(0,8))
  }
  if((Split-Path -Parent ([IO.Path]::GetFullPath($target))) -ne $old -or (Test-Path -LiteralPath $target)){throw "Unsafe archive target: $target"}
  $plan+=@(@{Source=$source;Target=$target})
}
$moved=0
foreach($item in $plan){
  try { Move-Item -LiteralPath $item.Source -Destination $item.Target; $moved++; Write-Host "Archived: $(Split-Path -Leaf $item.Source)" }
  catch { Write-Warning "Archive deferred for $(Split-Path -Leaf $item.Source): $($_.Exception.Message). Close the old app or Explorer tab and retry archive-old.ps1." }
}
Write-Host "Archived $moved of $($plan.Count) superseded folders; kept v$CurrentVersion"
