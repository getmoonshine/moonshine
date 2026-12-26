$ErrorActionPreference = 'Continue'
Set-Location $PSScriptRoot
Start-Transcript -Path "$PSScriptRoot\make-installer.log" -Force | Out-Null
function Fail($m) { Write-Host "=== STOPPED: $m" -ForegroundColor Red; Stop-Transcript | Out-Null; Read-Host 'Press Enter to close'; exit 1 }
$src = "$PSScriptRoot\src"
Write-Host "=== start $(Get-Date)"
if (-not (Test-Path "$src\Cargo.toml") -or -not (Test-Path "$src\launcher\dist\index.html")) { Fail 'The src folder is missing or incomplete. Extract the whole zip first.' }
# The public version: a number of its own, no Engine page, consoles at 30 (edition.rs).
$version = (Get-Content "$src\MOONSHINE_PUBLIC_VERSION" -Raw).Trim()
$env:MOONSHINE_PUBLIC = '1'

$vsw = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
if (-not (Test-Path $vsw)) { Fail 'vswhere not found (Visual Studio Build Tools missing)' }
$vs = & $vsw -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (-not $vs) { Fail 'Visual Studio C++ x64 tools not found' }
cmd /c "`"$vs\VC\Auxiliary\Build\vcvars64.bat`" >nul 2>&1 && set" | ForEach-Object { if ($_ -match '^([^=]+)=(.*)$') { Set-Item -Path "env:$($matches[1])" -Value $matches[2] } }
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { Fail 'cargo not found (Rust is not installed)' }
if (-not $env:DXC) {
  $d = Get-Command dxc.exe -ErrorAction SilentlyContinue
  if ($d) { $env:DXC = $d.Source }
  else {
    $f = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin" -Recurse -Filter dxc.exe -ErrorAction SilentlyContinue | Where-Object { $_.FullName -match '\\x64\\' } | Select-Object -First 1
    if ($f) { $env:DXC = $f.FullName }
  }
}
if (-not $env:DXC) { Fail 'dxc.exe (x64) not found' }
Write-Host "[1] tools ready, making the installer for the public Moonshine $version"

# The replacement shaders as they ship: the ones this PC runs with.
$name = '^[0-9a-f]{16}\.(compute|pixel|vertex|mesh)\.(dxil|views|interface|cbvs|srvs|tsrvs|tuavs)$'
$pack = @('D:\Moonshine\shader-replace', 'D:\Vodka\build-rc4\test-rc4\shader-replace', 'D:\Vodka\shader-replace') | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $pack) { Fail 'the shader-replace folder was not found. Run BUILD MOONSHINE.bat first.' }

# Microsoft's C++ runtime, which the core needs and a new PC may not have. Its licence lets programs bring it along.
$crt = Get-ChildItem "$vs\VC\Redist\MSVC\*\x64\Microsoft.VC*.CRT" -Directory -ErrorAction SilentlyContinue |
  Where-Object { $_.FullName -notmatch 'debug|onecore' -and (Test-Path "$($_.FullName)\vcruntime140_1.dll") -and (Test-Path "$($_.FullName)\msvcp140.dll") } |
  Sort-Object { [version](Get-Item "$($_.FullName)\vcruntime140.dll").VersionInfo.FileVersionRaw } | Select-Object -Last 1
if (-not $crt) { Fail "Microsoft's C++ runtime files were not found in $vs\VC\Redist. In the Visual Studio Installer, add 'C++ redistributable update' and run this again." }

# For any processor with AVX2, not this PC's alone, in a folder of its own.
$env:VODKA_BUILD_ID = '6d6f6f6e7368-' + (Get-Date -Format 'yyyyMMddHHmmss')
$env:CARGO_TARGET_DIR = "$PSScriptRoot\share-build"
# Rust writes the folders it builds from into the programs, and those carry this PC's user name: a plain word goes there instead.
$sep = [string][char]31
$plain = @("--remap-path-prefix=$env:USERPROFILE=build", "--remap-path-prefix=$PSScriptRoot=moonshine")
if ($env:CARGO_HOME) { $plain += "--remap-path-prefix=$env:CARGO_HOME=cargo" }
$env:RUSTFLAGS = $null
$env:CARGO_ENCODED_RUSTFLAGS = (@('-C', 'target-cpu=x86-64-v3') + $plain) -join $sep
Set-Location $src
# Built from what Moonshine learned on a drive (build-moonshine.ps1), as this PC's own copy is: the counts go into the
# program here, so nobody who installs it has to drive. The cpu and the folders' plain names do not change what the counts fit.
$lessons = 'D:\Moonshine\learn'
$kit = '1.100.1'   # the compiler the counts are of
$parts = @(Get-Item 'Cargo.lock', 'Cargo.toml') + @(Get-ChildItem 'crates', 'apps' -Recurse -Filter Cargo.toml) | Sort-Object FullName
$print = "$kit " + (($parts | ForEach-Object { (Get-FileHash $_.FullName).Hash.Substring(0, 8) }) -join '')
$counts = "$lessons\moonshine.profdata"
$fits = "$lessons\fits.txt"
if (-not (Test-Path $counts) -or -not (Test-Path $fits)) { Fail "nothing learned was found in $lessons. Run LEARN FROM A DRIVE.bat, drive, then BUILD MOONSHINE.bat, and run this again." }
if ((Get-Content $fits -Raw).Trim() -ne $print) { Fail 'what it learned is of a version made of other parts. Run LEARN FROM A DRIVE.bat for this one, drive, then BUILD MOONSHINE.bat, and run this again.' }
& rustc "+$kit" --version 2>$null | Out-Null
if ($LASTEXITCODE -ne 0) { Fail "the compiler for learned builds (Rust $kit) is missing. Run BUILD MOONSHINE.bat first." }
# (Under a name of its own: cargo sees new counts by their path alone.)
$named = "$lessons\counts-$((Get-FileHash $counts).Hash.Substring(0, 12)).profdata"
if (-not (Test-Path $named)) { Copy-Item $counts $named -Force }
$env:CARGO_ENCODED_RUSTFLAGS = (@('-C', 'target-cpu=x86-64-v3', '-C', "profile-use=$($named.Replace('\','/'))") + $plain) -join $sep
$env:MOONSHINE_BUILD_KIND = 'learned'
Write-Host '[2] building the game core for any PC, from what it learned (about 10 minutes)'
& cargo "+$kit" rustc --locked --release -p larp --bin moonshine-core --target x86_64-pc-windows-msvc '--' -C lto=thin -C codegen-units=1 2>&1 | ForEach-Object { "$_" }
if ($LASTEXITCODE -ne 0) { Fail "the core did not build (cargo exit code $LASTEXITCODE)" }
$env:MOONSHINE_BUILD_KIND = $null
$core = "$env:CARGO_TARGET_DIR\x86_64-pc-windows-msvc\release\moonshine-core.exe"
if (-not (Test-Path $core)) { Fail 'the core built but moonshine-core.exe is missing' }
$env:CARGO_ENCODED_RUSTFLAGS = $plain -join $sep
$env:CARGO_TARGET_DIR = "$PSScriptRoot\share-build\launcher"
Set-Location "$src\launcher\src-tauri"
Write-Host '[3] building the launcher (a few minutes)'
& cargo build --locked --release 2>&1 | ForEach-Object { "$_" }
if ($LASTEXITCODE -ne 0) { Fail "the launcher did not build (cargo exit code $LASTEXITCODE)" }
$launcher = "$env:CARGO_TARGET_DIR\release\larp-launcher.exe"
if (-not (Test-Path $launcher)) { Fail 'the launcher built but its exe is missing' }

Set-Location $PSScriptRoot
Write-Host '[4] gathering the files'
$stage = "$PSScriptRoot\share-build\files"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Force "$stage\shader-replace", "$stage\licenses", "$stage\source" | Out-Null
Copy-Item $core "$stage\moonshine-core.exe"
Copy-Item $launcher "$stage\Moonshine.exe"
Copy-Item "$src\LICENSE" $stage
(Get-Content "$src\MOONSHINE.md" -Raw -Encoding UTF8) -replace '^# Moonshine [\d.]+', "# Moonshine $version" | Set-Content "$stage\MOONSHINE.md" -Encoding UTF8
Copy-Item "$($crt.FullName)\*.dll" $stage
Write-Host "Microsoft's C++ runtime: $((Get-Item "$stage\vcruntime140.dll").VersionInfo.FileVersion)"
Copy-Item "$src\crates\larp-overlay\assets\OFL.txt" "$stage\licenses\Archivo-OFL.txt"
Copy-Item "$src\crates\larp-gpu\d3d12ma\LICENSE.txt" "$stage\licenses\D3D12MA-LICENSE.txt"
Copy-Item "$src\crates\larp-gpu\d3d12ma\NOTICES.txt" "$stage\licenses\D3D12MA-NOTICES.txt"
Copy-Item "$src\crates\larp-gpu\src\nis\LICENSE.txt" "$stage\licenses\NIS-LICENSE.txt"
Copy-Item "$src\crates\larp-ultrawide\CREDITS.txt" "$stage\licenses\VI-Ultrawide-CREDITS.txt"
Get-ChildItem $pack -File | Where-Object { $_.Name -match $name } | Copy-Item -Destination "$stage\shader-replace"
if (Test-Path "$pack\nvidia-od") {
  New-Item -ItemType Directory -Force "$stage\shader-replace\nvidia-od" | Out-Null
  Get-ChildItem "$pack\nvidia-od" -File | Where-Object { $_.Name -match $name } | Copy-Item -Destination "$stage\shader-replace\nvidia-od"
}
# The build of one of them for RX 9000 cards, made with the core above.
$rays = "$src\target\shader-replace\radeon-rays"
if (-not (Test-Path "$rays\6d7fe7745ab9c6d8.compute.dxil")) { Fail 'the shader for RX 9000 cards was not built' }
New-Item -ItemType Directory -Force "$stage\shader-replace\radeon-rays" | Out-Null
Copy-Item "$rays\6d7fe7745ab9c6d8.compute.dxil" "$stage\shader-replace\radeon-rays"
# Those with leaves in the shadows of trees, made with the core above.
$leafy = "$src\target\shader-replace\leafy"
if (@(Get-ChildItem "$leafy\*.dxil" -ErrorAction SilentlyContinue).Count -lt 10) { Fail 'the shaders for leafy tree shadows were not built' }
New-Item -ItemType Directory -Force "$stage\shader-replace\leafy" | Out-Null
Copy-Item "$leafy\*.dxil" "$stage\shader-replace\leafy"
# Those whose shadows of lamps hold still.
$still = "$src\target\shader-replace\steady"
if (@(Get-ChildItem "$still\*.dxil" -ErrorAction SilentlyContinue).Count -lt 5) { Fail 'the shaders for steady lamp shadows were not built' }
New-Item -ItemType Directory -Force "$stage\shader-replace\steady" | Out-Null
Copy-Item "$still\*.dxil" "$stage\shader-replace\steady"
if (@(Get-ChildItem "$stage\shader-replace" -File).Count -lt 100) { Fail "too few shaders in $pack" }
# Nothing that goes out may name this PC or its user.
$latin = [Text.Encoding]::GetEncoding(28591)
$names = @("Users\$env:USERNAME", "Users/$env:USERNAME", $env:COMPUTERNAME)
foreach ($f in Get-ChildItem $stage -Recurse -File) {
  $text = $latin.GetString([IO.File]::ReadAllBytes($f.FullName))
  foreach ($n in $names) {
    $wide = $latin.GetString([Text.Encoding]::Unicode.GetBytes($n))
    if ($text.IndexOf($n, [StringComparison]::OrdinalIgnoreCase) -ge 0 -or $text.IndexOf($wide, [StringComparison]::OrdinalIgnoreCase) -ge 0) { Fail "$($f.Name) has this PC's name or user name in it, so the installer was not made." }
  }
}
Write-Host 'Checked: no file carries this PC''s name or user name.'
# The GPL asks that whoever gets the program can get its source.
& "$env:SystemRoot\System32\tar.exe" -a -c -f "$stage\source\moonshine-source.zip" --exclude 'target' --exclude 'node_modules' -C $PSScriptRoot src
if ($LASTEXITCODE -ne 0 -or -not (Test-Path "$stage\source\moonshine-source.zip")) { Fail 'the source could not be packed' }

# What the uninstaller takes away: these files, and their folders if empty.
$un = "$PSScriptRoot\share-build\uninstall-files.nsh"
$files = Get-ChildItem $stage -Recurse -File | ForEach-Object { 'Delete "$INSTDIR\' + $_.FullName.Substring($stage.Length + 1) + '"' }
$dirs = Get-ChildItem $stage -Recurse -Directory | Sort-Object { $_.FullName.Length } -Descending | ForEach-Object { 'RMDir "$INSTDIR\' + $_.FullName.Substring($stage.Length + 1) + '"' }
[IO.File]::WriteAllLines($un, [string[]](@($files) + @($dirs)))

Write-Host '[5] making the installer'
$nsis = "$PSScriptRoot\share-build\nsis-3.11"
if (-not (Test-Path "$nsis\makensis.exe")) {
  $zip = "$PSScriptRoot\share-build\nsis.zip"
  [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
  $ProgressPreference = 'SilentlyContinue'
  try { Invoke-WebRequest 'https://github.com/tauri-apps/binary-releases/releases/download/nsis-3.11/nsis-3.11.zip' -OutFile $zip -UseBasicParsing } catch { Fail "the installer tool did not download ($_)" }
  if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne 'C7D27F780DDB6CFFB4730138CD1591E841F4B7EDB155856901CDF5F214394FA1') { Remove-Item $zip -Force; Fail 'the installer tool that downloaded is not the expected file' }
  Expand-Archive $zip "$PSScriptRoot\share-build" -Force
}
$folder = Join-Path ([Environment]::GetFolderPath('Desktop')) "Moonshine $version"
New-Item -ItemType Directory -Force $folder | Out-Null
$out = "$folder\MoonshineSetup-$version.exe"
& "$nsis\makensis.exe" /V2 "/DVERSION=$version" "/DPAYLOAD=$stage" "/DICON=$src\launcher\src-tauri\icons\icon.ico" "/DOUTFILE=$out" "/DUNINSTALL_FILES=$un" "$PSScriptRoot\moonshine-setup.nsi" 2>&1 | ForEach-Object { "$_" }
if ($LASTEXITCODE -ne 0 -or -not (Test-Path $out)) { Fail 'the installer was not made' }
# What the Update button reads. It goes on the page beside the installer (self_update.rs).
$page = "{`n  `"version`": `"$version`",`n  `"file`": `"MoonshineSetup-$version.exe`",`n  `"sha256`": `"$((Get-FileHash $out -Algorithm SHA256).Hash.ToLower())`"`n}`n"
[IO.File]::WriteAllText("$folder\moonshine-update.json", $page)
Write-Host "=== DONE $(Get-Date). $out ($([math]::Round((Get-Item $out).Length / 1MB)) MB)" -ForegroundColor Green
Write-Host 'People need only that file. moonshine-update.json is for your page: put both there.' -ForegroundColor Green
if (-not (Get-Content "$src\MOONSHINE_UPDATE_URL" -Raw)) { Write-Host 'NOTE: no update page is linked in this version yet, so its Update button finds nothing.' -ForegroundColor Yellow }
Stop-Transcript | Out-Null
Read-Host 'Press Enter to close'
