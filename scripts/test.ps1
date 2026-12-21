$ErrorActionPreference = "Stop"
. (Join-Path $PSScriptRoot "env.ps1")

cargo test --workspace
npm.cmd test

