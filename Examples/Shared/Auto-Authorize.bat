<# :
@echo off
setlocal
:: %~dp0 includes a trailing backslash
set "BASE_DIR=%~dp0"
set "FULL_PATH=%~f0"

:: 1. Check for Admin Rights
fltmc >nul 2>&1 || (
    echo Requesting Administrator privileges...
    powershell -NoProfile -ExecutionPolicy Bypass -Command "Start-Process -FilePath 'powershell.exe' -ArgumentList '-NoProfile -ExecutionPolicy Bypass -Command ""$scriptDir=''%BASE_DIR%''; $scriptPath=''%FULL_PATH%''; iex ([System.IO.File]::ReadAllText(''%FULL_PATH%''))""' -Verb RunAs"
    exit /b
)

:: 2. Run the PowerShell logic if already Admin
powershell -NoProfile -ExecutionPolicy Bypass -Command "$scriptDir='%BASE_DIR%'; $scriptPath='%FULL_PATH%'; iex ([System.IO.File]::ReadAllText('%FULL_PATH%'))"
exit /b
#>

# --- POWERSHELL LOGIC STARTS HERE ---

Set-Location $scriptDir

Write-Host "--- Setup Starting (Running as Admin) ---" -ForegroundColor Cyan
Write-Host "Checking Folder: $scriptDir" -ForegroundColor Gray

# ----------------------
# 1. Import All .CER Files
# ----------------------
$certFiles = Get-ChildItem -Path $scriptDir -Filter *.cer -File
if ($certFiles.Count -gt 0) {
    foreach ($cert in $certFiles) {
        Write-Host "Importing certificate: $($cert.Name)" -ForegroundColor Cyan
        try {
            Import-Certificate -FilePath $cert.FullName -CertStoreLocation Cert:\LocalMachine\Root -ErrorAction Stop
            Write-Host "Successfully Imported!" -ForegroundColor Green
        } catch {
            Write-Host "Failed to import: $_" -ForegroundColor Red
        }
    }
} else {
    Write-Host "No .cer files found." -ForegroundColor Yellow
}

# -----------------------
# 2. Find 7-Zip Executable
# -----------------------
$sevenZipPath = $null
$possible7z = @(
    "$env:ProgramFiles\7-Zip\7z.exe",
    "${env:ProgramFiles(x86)}\7-Zip\7z.exe",
    (Join-Path $scriptDir "7z.exe")
)

foreach ($p in $possible7z) { if (Test-Path $p) { $sevenZipPath = $p; break } }

if (-not $sevenZipPath) {
    Write-Host "`n[!] 7-Zip (7z.exe) not found!" -ForegroundColor Red
} else {
    Write-Host "`nUsing 7-Zip: $sevenZipPath" -ForegroundColor Cyan

    # --------------------
    # 3. Extract Archives (Reliable Search)
    # --------------------
    # Using a simple filter and checking extensions manually is the most reliable way
    $archives = Get-ChildItem -Path $scriptDir -File | Where-Object { $_.Extension -match '\.(zip|7z)$' }

    if ($archives.Count -eq 0) {
        Write-Host "No .zip or .7z files found in the folder." -ForegroundColor Yellow
    } else {
        foreach ($arc in $archives) {
            Write-Host "`nExtracting: $($arc.Name) ..." -ForegroundColor Cyan
            
            # -y : Overwrite existing files
            # -o : Output to current script directory
            & "$sevenZipPath" x "$($arc.FullName)" "-o$scriptDir" -y | Out-Null

            if ($LASTEXITCODE -ne 0) {
                Write-Host "Password required for $($arc.Name)" -ForegroundColor Yellow
                $pw = Read-Host "Enter password" 
                & "$sevenZipPath" x "$($arc.FullName)" "-o$scriptDir" -p"$pw" -y
                
                if ($LASTEXITCODE -eq 0) {
                    Write-Host "Extracted with password." -ForegroundColor Green
                } else {
                    Write-Host "Extraction failed (Check password)." -ForegroundColor Red
                }
            } else {
                Write-Host "Extracted successfully." -ForegroundColor Green
            }
        }
    }
}

Write-Host "`n--- All Tasks Done! ---" -ForegroundColor Cyan
Read-Host "Press Enter to close"