# Run in a checkout with existing Rust, Python, Node and pnpm.
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "../..")
function Run-Check {
    param([string]$Name, [scriptblock]$Body)
    Write-Host "=== $Name ==="
    & $Body
    if ($LASTEXITCODE -ne 0) { throw "$Name failed ($LASTEXITCODE)" }
}
foreach ($tool in @("git","cargo","python","pnpm")) {
    if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) { throw "Missing prerequisite: $tool" }
}
Run-Check "Git SHA" { git rev-parse HEAD }
Run-Check "Git worktree" { git status --short --branch }
Run-Check "CLI bridge mock tests" { python -m unittest discover -s tools/provider_bridge -p "test_*.py" -v }
Run-Check "Kontakt catalog mock tests" { python -m unittest discover -s tools/arrangement_performance -p "test_*.py" -v }
Run-Check "Arrangement Rust tests" { cargo test --locked -p ai-daw-daemon --lib --no-default-features arrangement_ }
Run-Check "Full daemon tests" { cargo test --locked -p ai-daw-daemon --lib --no-default-features }
Run-Check "Headless build" { cargo build --locked -p ai-daw-daemon --no-default-features --bin aidawd }
Run-Check "Frontend dictionaries" { pnpm i18n:check }
Run-Check "Frontend build" { pnpm build }
Write-Host "OFFLINE_GATE_PASS (real providers, desktop, Kontakt, audio and Vera UAT NOT RUN)"
