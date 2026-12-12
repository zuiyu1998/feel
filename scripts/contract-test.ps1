# Windows 本地契约测试：使用 .dev\venv 里的 schemathesis。
# 前置条件同 scripts/contract-test.sh。
$ErrorActionPreference = 'Stop'

$spec = if ($env:CONTRACT_SPEC) { $env:CONTRACT_SPEC } else { 'docs\feel-contracts\openapi.yaml' }
$base = if ($env:CONTRACT_BASE_URL) { $env:CONTRACT_BASE_URL } else { 'http://127.0.0.1:8080/api/v1' }
$examples = if ($env:CONTRACT_EXAMPLES) { $env:CONTRACT_EXAMPLES } else { '15' }

$st = '.dev\venv\Scripts\schemathesis.exe'
if (-not (Test-Path $st)) {
    throw '缺少 schemathesis：python -m venv .dev\venv; .dev\venv\Scripts\pip install schemathesis'
}

& $st run $spec -u $base -n $examples --phases fuzzing -w 1
exit $LASTEXITCODE
