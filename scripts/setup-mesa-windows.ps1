# Mesa software OpenGL for hupu-crawler (VM / RDP / no GPU)
# Run: .\setup-mesa-windows.ps1

$ErrorActionPreference = "Stop"
$MesaVersion = "26.1.6"
$Url = "https://github.com/pal1000/mesa-dist-win/releases/download/$MesaVersion/mesa3d-${MesaVersion}-release-msvc.7z"
$Dir = $PSScriptRoot
$Temp = Join-Path $env:TEMP ("mesa-hupu-" + $MesaVersion)
$Archive = Join-Path $Temp "mesa.7z"

Write-Host ">>> Target: $Dir"
New-Item -ItemType Directory -Force -Path $Temp | Out-Null

function Find-7Zip {
    $paths = @()
    if ($env:ProgramFiles) {
        $paths += (Join-Path $env:ProgramFiles "7-Zip\7z.exe")
    }
    $pf86 = ${env:ProgramFiles(x86)}
    if ($pf86) {
        $paths += (Join-Path $pf86 "7-Zip\7z.exe")
    }
    foreach ($p in $paths) {
        if (Test-Path -LiteralPath $p) {
            return $p
        }
    }
    return $null
}

$7z = Find-7Zip
if (-not $7z) {
    Write-Host ""
    Write-Host "ERROR: 7-Zip not found. Install from https://www.7-zip.org/" -ForegroundColor Red
    Write-Host "Then run this script again."
    exit 1
}

Write-Host ">>> Download Mesa $MesaVersion (~70MB)..."
$downloaded = $false
if (Get-Command curl.exe -ErrorAction SilentlyContinue) {
    & curl.exe -L --retry 3 -o $Archive $Url
    if ($LASTEXITCODE -eq 0 -and (Test-Path -LiteralPath $Archive)) {
        $downloaded = $true
    }
}
if (-not $downloaded) {
    Write-Host ">>> curl failed, trying Invoke-WebRequest..."
    Invoke-WebRequest -Uri $Url -OutFile $Archive -UseBasicParsing
    $downloaded = Test-Path -LiteralPath $Archive
}
if (-not $downloaded) {
    Write-Host "ERROR: download failed" -ForegroundColor Red
    exit 1
}

Write-Host ">>> Extract..."
& $7z x $Archive ("-o" + $Temp) -y | Out-Null
if ($LASTEXITCODE -ne 0) {
    Write-Host "ERROR: 7z extract failed" -ForegroundColor Red
    exit 1
}

$dllNames = @("opengl32.dll", "libgallium_wgl.dll", "dxil.dll")
$found = @()
foreach ($name in $dllNames) {
    $items = Get-ChildItem -Path $Temp -Recurse -Filter $name -ErrorAction SilentlyContinue
    foreach ($item in $items) {
        if ($item.FullName -match '\\x64\\') {
            $found += $item
            break
        }
    }
}

if ($found.Count -lt 2) {
    Write-Host "ERROR: x64 OpenGL DLLs not found in archive" -ForegroundColor Red
    exit 1
}

Write-Host ">>> Copy DLLs..."
foreach ($f in $found) {
    $dest = Join-Path $Dir $f.Name
    Copy-Item -LiteralPath $f.FullName -Destination $dest -Force
    Write-Host ("  + " + $f.Name)
}

$local = Join-Path $Dir "hupu-crawler.exe.local"
New-Item -ItemType File -Force -Path $local | Out-Null
Write-Host ">>> Created hupu-crawler.exe.local"
Write-Host ""
Write-Host "Done. Run hupu-crawler.exe or start.bat"
