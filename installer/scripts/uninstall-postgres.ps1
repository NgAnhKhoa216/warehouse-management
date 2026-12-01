<#
.SYNOPSIS
  Removes the WMS-PostgreSQL service and its binaries.
  Data (%ProgramData%\WarehouseManagement) is KEPT unless -RemoveData is given.
  Backups in %ProgramData%\WarehouseManagement\backups are always kept.
#>
[CmdletBinding()]
param([switch]$RemoveData)

$ErrorActionPreference = "Stop"
$ServiceName = "WMS-PostgreSQL"
$DataRoot = Join-Path $env:ProgramData "WarehouseManagement"
$PgHome = Join-Path $env:ProgramFiles "WarehouseManagement PostgreSQL\16"
$LogDir = Join-Path $DataRoot "logs"
New-Item -ItemType Directory -Force -Path $LogDir | Out-Null
Start-Transcript -Path (Join-Path $LogDir "uninstall-postgres.log") -Append | Out-Null

try {
  $service = Get-Service -Name $ServiceName -ErrorAction SilentlyContinue
  if ($service) {
    if ($service.Status -ne "Stopped") { Stop-Service $ServiceName -Force }
    & sc.exe delete $ServiceName | Out-Null
    Write-Host "Service $ServiceName removed."
  }
  if (Test-Path $PgHome) {
    Remove-Item -Recurse -Force $PgHome
    $parent = Split-Path -Parent $PgHome
    if (-not (Get-ChildItem $parent -ErrorAction SilentlyContinue)) { Remove-Item -Force $parent -ErrorAction SilentlyContinue }
  }
  if ($RemoveData) {
    foreach ($d in @("pgdata", "config")) {
      $p = Join-Path $DataRoot $d
      if (Test-Path $p) { Remove-Item -Recurse -Force $p; Write-Host "Removed $p" }
    }
    Write-Host "Backups were kept in $(Join-Path $DataRoot 'backups')."
  } else {
    Write-Host "Data kept in $DataRoot."
  }
  Stop-Transcript | Out-Null
  exit 0
} catch {
  Write-Host "ERROR: $($_.Exception.Message)"
  Stop-Transcript | Out-Null
  exit 1
}
