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
    "foreach ($name in $names) {" ^
    "    $path = Join-Path $out $name;" ^
    "    if (Test-Path -LiteralPath $path) {" ^
    "        try { [IO.File]::Open($path, 'Open', 'Write', 'None').Dispose() }" ^
    "        catch { throw ('Cannot update ' + $path + '. Exit the tray app and close any open files.') }" ^
    "    }" ^
    "};" ^
    "Copy-Item -LiteralPath $files.FullName -Destination $out -Force;" ^
    "Write-Host ('Built ' + ($names -join ', ') + ' in ' + $out);" ^
    "Start-Process -FilePath (Join-Path $out 'peripheral-center.exe') -WorkingDirectory $out"
if errorlevel 1 goto failed

popd
exit /b 0

:failed
popd
exit /b 1
