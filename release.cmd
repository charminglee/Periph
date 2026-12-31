@echo off
setlocal EnableExtensions DisableDelayedExpansion
pushd "%~dp0" || exit /b 1

if not exist ".tmp\" mkdir ".tmp"
if not exist ".tmp\" goto failed
set "TEMP=%CD%\.tmp"
set "TMP=%TEMP%"

pwsh -NoLogo -NoProfile -NonInteractive -Command ^
    "$ErrorActionPreference = 'Stop';" ^
    "$names = 'peripheral-center.exe', 'agent.exe', 'peripheral-cli.exe';" ^
    "$built = cargo build --release --workspace --locked --message-format=json-render-diagnostics | ConvertFrom-Json | Where-Object executable;" ^
    "if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE };" ^
    "$files = $built | ForEach-Object { Get-Item -LiteralPath $_.executable } | Where-Object { $_.Name -in $names };" ^
    "if (!$files -or (Compare-Object $names $files.Name)) { throw 'Unexpected set of application binaries.' };" ^
    "$out = (New-Item -ItemType Directory -Path 'release' -Force).FullName;" ^
    "$targets = $names | ForEach-Object { Join-Path $out $_ };" ^
    "foreach ($p in (Get-Process -Name 'peripheral-center', 'peripheral-cli' -ErrorAction SilentlyContinue)) {" ^
    "    Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue;" ^
    "    try { [void]$p.WaitForExit(5000) } catch {}" ^
    "};" ^
    "if (Get-Process -Name 'agent' -ErrorAction SilentlyContinue) {" ^
    "    $clis = @(($files | Where-Object Name -eq 'peripheral-cli.exe').FullName, (Join-Path $out 'peripheral-cli.exe')) | Where-Object { Test-Path -LiteralPath $_ };" ^
    "    foreach ($cli in $clis) {" ^
    "        try { & $cli agent quit *> $null } catch {};" ^
    "        if ($LASTEXITCODE -eq 0) { break }" ^
    "    };" ^
    "    $global:LASTEXITCODE = 0" ^
    "};" ^
    "$locked = {" ^
    "    $targets | Where-Object {" ^
    "        if (!(Test-Path -LiteralPath $_)) { return $false };" ^
    "        try { [IO.File]::Open($_, 'Open', 'Write', 'None').Dispose(); $false } catch { $true }" ^
    "    }" ^
    "};" ^
    "$deadline = [DateTime]::UtcNow.AddSeconds(5);" ^
    "while (($busy = @(& $locked)) -and [DateTime]::UtcNow -lt $deadline) { Start-Sleep -Milliseconds 100 };" ^
    "if ($busy) {" ^
    "    Get-Process -Name ($names -replace '\.exe$', '') -ErrorAction SilentlyContinue |" ^
    "        Where-Object { try { $_.Path -in $busy } catch { $false } } |" ^
    "        ForEach-Object {" ^
    "            Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue;" ^
    "            try { [void]$_.WaitForExit(5000) } catch {}" ^
    "        };" ^
    "    $deadline = [DateTime]::UtcNow.AddSeconds(2);" ^
    "    while (($busy = @(& $locked)) -and [DateTime]::UtcNow -lt $deadline) { Start-Sleep -Milliseconds 100 }" ^
    "};" ^
    "if ($busy) {" ^
    "    $elevated = Get-Process -Name ($names -replace '\.exe$', '') -ErrorAction SilentlyContinue | Where-Object { try { -not $_.Path } catch { $true } };" ^
    "    $isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator);" ^
    "    if ($elevated -and !$isAdmin) {" ^
    "        $list = ($busy | ForEach-Object { '''' + ($_ -replace '''', '''''') + '''' }) -join ',';" ^
    "        $cmd = 'Get-Process -ErrorAction SilentlyContinue | Where-Object { try { $_.Path -in @(' + $list + ') } catch { $false } } | Stop-Process -Force -ErrorAction SilentlyContinue';" ^
    "        $enc = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($cmd));" ^
    "        try { Start-Process pwsh -Verb RunAs -Wait -WindowStyle Hidden -ArgumentList '-NoLogo', '-NoProfile', '-NonInteractive', '-EncodedCommand', $enc } catch {};" ^
    "        $deadline = [DateTime]::UtcNow.AddSeconds(3);" ^
    "        while (($busy = @(& $locked)) -and [DateTime]::UtcNow -lt $deadline) { Start-Sleep -Milliseconds 100 }" ^
    "    }" ^
    "};" ^
    "if ($busy) { throw ('Cannot update ' + ($busy -join ', ') + '. Exit the tray app and close any open files.') };" ^
    "Copy-Item -LiteralPath $files.FullName -Destination $out -Force;" ^
    "Write-Host ('Built ' + ($names -join ', ') + ' in ' + $out);" ^
    "Start-Process -FilePath (Join-Path $out 'peripheral-center.exe') -WorkingDirectory $out"
if errorlevel 1 goto failed

popd
exit /b 0

:failed
popd
exit /b 1
