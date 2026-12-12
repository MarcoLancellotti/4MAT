#Requires -Version 5.1
[CmdletBinding()]
param([switch]$Setup,[switch]$Light,[switch]$Distribution)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$userDir = [Environment]::GetFolderPath('UserProfile')
$oldFlags = $env:CARGO_ENCODED_RUSTFLAGS
$oldCl = $env:_CL_
$oldTarget = $env:CARGO_TARGET_DIR
$oldCargoHome=$env:CARGO_HOME
$oldNpmCache=$env:npm_config_cache
Push-Location $root
try {
    $flags = @()
    if ($oldFlags) { $flags += $oldFlags.Split([char]31) }
    elseif ($env:RUSTFLAGS) { $flags += ($env:RUSTFLAGS -split '\s+' | Where-Object { $_ }) }
    foreach ($pair in @(@($userDir,'build'),@($root,'4mat'))) {
        foreach ($prefix in @($pair[0], $pair[0].Replace('\','/'))) {
            $flags += "--remap-path-prefix=$prefix=$($pair[1])"
        }
    }
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
    $env:_CL_ = "$oldCl /pathmap:`"$userDir=build`" /pathmap:`"$root=4mat`""
    if ($Distribution -and !$Light) { throw 'Distribution requires -Light.' }
    $mode = if ($Distribution) {'Distribution'} elseif ($Light) {'Light'} else {'Full'}
    $env:CARGO_TARGET_DIR = Join-Path $root ".build/$mode/target"
    $env:CARGO_HOME=Join-Path $root ".build/$mode/cargo-home"
    $env:npm_config_cache=Join-Path $root ".build/$mode/npm-cache"
    $config = @()
    if ($Distribution) { $config = @('--config','src-tauri/distribution.json') }
    elseif (!$Light) { $config = @('--config','src-tauri/full.json') }
    [string[]]$bundle = if ($Setup) { @('--bundles','nsis') } else { @('--no-bundle') }
    & npm.cmd run tauri -- build @config @bundle -- --locked
    if ($LASTEXITCODE) {throw 'Windows build failed.'}
    $binary = if ($Light) {'4MAT.exe'} else {'4MAT-Full-Test.exe'}
    $exe = Join-Path $env:CARGO_TARGET_DIR "release/$binary" 
    & python -B scripts/check-release-paths.py $exe
    if ($LASTEXITCODE) {throw 'A local profile path was found in the executable.'}
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $oldFlags
    $env:_CL_ = $oldCl
    $env:CARGO_TARGET_DIR = $oldTarget
    $env:CARGO_HOME=$oldCargoHome
    $env:npm_config_cache=$oldNpmCache
    Pop-Location
}
