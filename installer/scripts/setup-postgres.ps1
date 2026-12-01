<#
.SYNOPSIS
  Installs (or repairs / reuses) the local PostgreSQL server used by Quan Ly Kho.

.DESCRIPTION
  Default mode (bundled server):
    * copies the bundled PostgreSQL binaries to "%ProgramFiles%\WarehouseManagement PostgreSQL\16"
    * initialises a cluster in "%ProgramData%\WarehouseManagement\pgdata" (kept across updates/uninstall)
    * listens on localhost only, SCRAM-SHA-256 authentication, free port starting at 54329
    * registers the Windows service "WMS-PostgreSQL" (automatic start, restart on failure)
    * creates the non-superuser role "wms_app" and the database "wms"
    * writes "%ProgramData%\WarehouseManagement\config\database.json" for the application
  Running it again is safe: an existing cluster/config is reused (upgrade / repair path).

  Reuse mode (-UseExisting): creates the role and database on a PostgreSQL server that is
  already installed on this machine. Needs that server's superuser credentials once; they are not stored.

  Requires an elevated PowerShell (Windows PowerShell 5.1 or later).

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File setup-postgres.ps1 -PgSource "C:\Program Files\Quan Ly Kho\pgsql"
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File setup-postgres.ps1 -UseExisting -Port 5432 -PgBin "C:\Program Files\PostgreSQL\16\bin" -SuperUser postgres
#>
[CmdletBinding()]
param(
  [string]$PgSource,
  [switch]$UseExisting,
  [int]$Port = 0,
  [string]$PgBin,
  [string]$SuperUser = "postgres",
  [string]$SuperPassword
)

$ErrorActionPreference = "Stop"
$ServiceName = "WMS-PostgreSQL"
$AppRole = "wms_app"
$AppDb = "wms"
$DataRoot = Join-Path $env:ProgramData "WarehouseManagement"
$ConfigDir = Join-Path $DataRoot "config"
$ConfigFile = Join-Path $ConfigDir "database.json"
$SuperFile = Join-Path $ConfigDir "postgres-superuser.txt"
$PgData = Join-Path $DataRoot "pgdata"
$LogDir = Join-Path $DataRoot "logs"
$BackupDir = Join-Path $DataRoot "backups"
$PgHome = Join-Path $env:ProgramFiles "WarehouseManagement PostgreSQL\16"

New-Item -ItemType Directory -Force -Path $DataRoot, $ConfigDir, $LogDir, $BackupDir | Out-Null
Start-Transcript -Path (Join-Path $LogDir "setup-postgres.log") -Append | Out-Null

function Fail([string]$msg) {
  Write-Host "ERROR: $msg"
  Stop-Transcript | Out-Null
  exit 1
}

function New-Secret([int]$len = 32) {
  $chars = [char[]]"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789"
  $bytes = New-Object byte[] $len
  [System.Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($bytes)
  -join ($bytes | ForEach-Object { $chars[$_ % $chars.Length] })
}

function Test-PortFree([int]$p) {
  $l = New-Object System.Net.Sockets.TcpListener([System.Net.IPAddress]::Loopback, $p)
  try { $l.Start(); $l.Stop(); return $true } catch { return $false }
}

function Invoke-Native([string]$exe, [string[]]$arguments) {
  & $exe @arguments
  if ($LASTEXITCODE -ne 0) { throw "$([IO.Path]::GetFileName($exe)) failed with exit code $LASTEXITCODE" }
}

function Set-Acl-Simple([string]$path, [string[]]$grants) {
  # Replace inherited permissions with an explicit list: SYSTEM + Administrators + $grants.
  $inh = ""
  if (Test-Path $path -PathType Container) { $inh = "(OI)(CI)" }
  $arguments = @($path, "/inheritance:r", "/grant:r", "*S-1-5-18:${inh}F", "/grant:r", "*S-1-5-32-544:${inh}F")
  foreach ($g in $grants) { $arguments += @("/grant:r", $g) }
  Invoke-Native "icacls.exe" $arguments
}

function Invoke-Sql([string]$bin, [int]$p, [string]$user, [string]$password, [string]$db, [string]$sql) {
  $env:PGPASSWORD = $password
  try {
    $out = & (Join-Path $bin "psql.exe") -h 127.0.0.1 -p $p -U $user -d $db -v ON_ERROR_STOP=1 -tAc $sql
    if ($LASTEXITCODE -ne 0) { throw "psql failed with exit code $LASTEXITCODE" }
    return $out
  } finally { Remove-Item Env:PGPASSWORD -ErrorAction SilentlyContinue }
}

function Wait-Ready([string]$bin, [int]$p) {
  for ($i = 0; $i -lt 60; $i++) {
    & (Join-Path $bin "pg_isready.exe") -h 127.0.0.1 -p $p | Out-Null
    if ($LASTEXITCODE -eq 0) { return }
    Start-Sleep -Seconds 1
  }
  throw "PostgreSQL did not become ready on port $p"
}

function Ensure-AppDatabase([string]$bin, [int]$p, [string]$su, [string]$suPass, [string]$appPass) {
  $exists = Invoke-Sql $bin $p $su $suPass "postgres" "SELECT 1 FROM pg_roles WHERE rolname = '$AppRole'"
  if ($exists -eq "1") {
    Invoke-Sql $bin $p $su $suPass "postgres" "ALTER ROLE $AppRole WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE PASSWORD '$appPass'" | Out-Null
  } else {
    Invoke-Sql $bin $p $su $suPass "postgres" "CREATE ROLE $AppRole WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE PASSWORD '$appPass'" | Out-Null
  }
  $dbExists = Invoke-Sql $bin $p $su $suPass "postgres" "SELECT 1 FROM pg_database WHERE datname = '$AppDb'"
  if ($dbExists -ne "1") {
    Invoke-Sql $bin $p $su $suPass "postgres" "CREATE DATABASE $AppDb OWNER $AppRole ENCODING 'UTF8' TEMPLATE template0" | Out-Null
  }
  Invoke-Sql $bin $p $su $suPass "postgres" "REVOKE ALL ON DATABASE $AppDb FROM PUBLIC; GRANT ALL ON DATABASE $AppDb TO $AppRole" | Out-Null
}

function Write-Config([int]$p, [string]$appPass, [string]$bin) {
  $cfg = [ordered]@{ host = "127.0.0.1"; port = $p; database = $AppDb; username = $AppRole; password = $appPass; pg_bin_dir = $bin }
  $json = $cfg | ConvertTo-Json
  [IO.File]::WriteAllText($ConfigFile, $json, (New-Object System.Text.UTF8Encoding($false)))
  # The app runs as the signed-in user and must read it; nobody but admins may change it.
  Set-Acl-Simple $ConfigFile @("*S-1-5-32-545:R")
}

try {
  $IsAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
  if (-not $IsAdmin) { Fail "Run this script as Administrator." }

  # The app (normal user) writes logs and backups here.
  Invoke-Native "icacls.exe" @($LogDir, "/grant", "*S-1-5-32-545:(OI)(CI)M")
  Invoke-Native "icacls.exe" @($BackupDir, "/grant", "*S-1-5-32-545:(OI)(CI)M")

  # ---------------------------------------------------------------- reuse an existing server
  if ($UseExisting) {
    if ($Port -le 0) { Fail "-Port is required with -UseExisting" }
    if (-not $PgBin -or -not (Test-Path (Join-Path $PgBin "psql.exe"))) { Fail "-PgBin must point to the bin folder of the existing PostgreSQL (psql.exe, pg_dump.exe)" }
    if (-not $SuperPassword) {
      $sec = Read-Host -AsSecureString "Password for PostgreSQL user '$SuperUser'"
      $SuperPassword = [Runtime.InteropServices.Marshal]::PtrToStringAuto([Runtime.InteropServices.Marshal]::SecureStringToBSTR($sec))
    }
    $appPass = New-Secret
    Ensure-AppDatabase $PgBin $Port $SuperUser $SuperPassword $appPass
    Write-Config $Port $appPass $PgBin
    Write-Host "OK: database '$AppDb' and role '$AppRole' are ready on the existing server (port $Port)."
    Stop-Transcript | Out-Null
    exit 0
  }

  # ---------------------------------------------------------------- bundled server
  if (-not $PgSource) { $PgSource = Join-Path (Split-Path -Parent $PSScriptRoot) "pgsql" }
  $service = Get-Service -Name $ServiceName -ErrorAction SilentlyContinue
  $existingCfg = $null
  if (Test-Path $ConfigFile) { $existingCfg = Get-Content $ConfigFile -Raw | ConvertFrom-Json }
  $clusterExists = Test-Path (Join-Path $PgData "PG_VERSION")

  if ($existingCfg -and -not $clusterExists -and -not $service) {
    # Configured with -UseExisting earlier: keep using that server.
    Write-Host "Config points to an existing PostgreSQL server ($($existingCfg.host):$($existingCfg.port)); nothing to install."
    Stop-Transcript | Out-Null
    exit 0
  }


  # Copy/upgrade binaries (only from a real bundle; skip if the bundle is empty).
  if (Test-Path (Join-Path $PgSource "bin\postgres.exe")) {
    if ($service -and $service.Status -eq "Running") { Stop-Service $ServiceName -Force }
    New-Item -ItemType Directory -Force -Path $PgHome | Out-Null
    & robocopy.exe $PgSource $PgHome /MIR /NFL /NDL /NJH /NJS /NP | Out-Null
    if ($LASTEXITCODE -ge 8) { Fail "Copying PostgreSQL binaries failed (robocopy $LASTEXITCODE)" }
  } elseif (-not (Test-Path (Join-Path $PgHome "bin\postgres.exe"))) {
    Fail "PostgreSQL binaries not found in '$PgSource' and no previous installation in '$PgHome'."
  }
  $Bin = Join-Path $PgHome "bin"

  if ($clusterExists) {
    # Upgrade / repair: keep the data, re-register the service if needed.
    if (-not $existingCfg) { Fail "A database cluster exists in '$PgData' but '$ConfigFile' is missing. Restore the config file or move the pgdata folder away (it contains your data)." }
    $Port = [int]$existingCfg.port
    Write-Host "Existing cluster found (port $Port), keeping data."
  } else {
    # Fresh cluster.
    if ($Port -le 0) {
      $Port = 54329
      while (-not (Test-PortFree $Port)) { $Port++; if ($Port -gt 54400) { Fail "No free port between 54329 and 54400" } }
    }
    $superPass = New-Secret
    $pwFile = Join-Path $env:TEMP ("wms-pw-" + [guid]::NewGuid() + ".txt")
    [IO.File]::WriteAllText($pwFile, $superPass, (New-Object System.Text.UTF8Encoding($false)))
    try {
      New-Item -ItemType Directory -Force -Path $PgData | Out-Null
      & (Join-Path $Bin "initdb.exe") -D $PgData -U postgres --pwfile=$pwFile -A scram-sha-256 -E UTF8 --locale-provider=icu --icu-locale=und --locale=C
      if ($LASTEXITCODE -ne 0) {
        Write-Host "initdb with ICU failed, retrying with the C locale"
        Remove-Item -Recurse -Force $PgData; New-Item -ItemType Directory -Force -Path $PgData | Out-Null
        Invoke-Native (Join-Path $Bin "initdb.exe") @("-D", $PgData, "-U", "postgres", "--pwfile=$pwFile", "-A", "scram-sha-256", "-E", "UTF8", "--no-locale")
      }
    } finally { Remove-Item -Force $pwFile -ErrorAction SilentlyContinue }

    # Localhost only.
    Add-Content -Path (Join-Path $PgData "postgresql.conf") -Encoding ASCII -Value @(
      "", "# --- Quan Ly Kho ---",
      "listen_addresses = 'localhost'",
      "port = $Port",
      "password_encryption = 'scram-sha-256'",
      "logging_collector = on",
      "log_directory = 'log'",
      "log_rotation_age = 7d"
    )
    Set-Content -Path (Join-Path $PgData "pg_hba.conf") -Encoding ASCII -Value @(
      "# TYPE  DATABASE  USER  ADDRESS        METHOD",
      "host    all       all   127.0.0.1/32   scram-sha-256",
      "host    all       all   ::1/128        scram-sha-256"
    )
    [IO.File]::WriteAllText($SuperFile, "postgres`r`n$superPass`r`n", (New-Object System.Text.UTF8Encoding($false)))
    Set-Acl-Simple $SuperFile @()
  }

  # The service account owns the data directory; regular users get no access.
  Set-Acl-Simple $PgData @("*S-1-5-20:(OI)(CI)F")

  if (-not $service) {
    Invoke-Native (Join-Path $Bin "pg_ctl.exe") @("register", "-N", $ServiceName, "-U", "NT AUTHORITY\NetworkService", "-D", $PgData, "-S", "auto", "-w")
  }
  & sc.exe failure $ServiceName reset= 86400 actions= restart/5000/restart/15000/restart/60000 | Out-Null
  & sc.exe description $ServiceName "PostgreSQL database for Quan Ly Kho (localhost only)" | Out-Null
  Start-Service $ServiceName
  Wait-Ready $Bin $Port

  if (-not $clusterExists) {
    $appPass = New-Secret
    Ensure-AppDatabase $Bin $Port "postgres" $superPass $appPass
    Write-Config $Port $appPass $Bin
  } else {
    # Keep credentials, refresh the binary path (it may have moved with an upgrade).
    Write-Config $Port $existingCfg.password $Bin
  }

  Write-Host "OK: service '$ServiceName' running on 127.0.0.1:$Port, database '$AppDb', role '$AppRole'."
  Stop-Transcript | Out-Null
  exit 0
} catch {
  Fail $_.Exception.Message
}
