#!/usr/bin/env bash
# 契约测试：对运行中的服务跑 schemathesis。
#
# 前置：
#   1. 契约子模块为 v1.2+（docs/feel-contracts/openapi.yaml）
#   2. 服务已启动，且已 seed 演示数据、ENABLE_DEV_API=true
#   3. 服务端设置 RATE_LIMIT_PER_MINUTE=0（否则契约测试会被 429 限流）
#
# 单 worker 运行：/dev/reset 会清空数据，多 worker 会与其它用例互相干扰。
set -euo pipefail

SPEC="${CONTRACT_SPEC:-docs/feel-contracts/openapi.yaml}"
BASE_URL="${CONTRACT_BASE_URL:-http://127.0.0.1:8080/api/v1}"
EXAMPLES="${CONTRACT_EXAMPLES:-10}"

SEEDS="${CONTRACT_SEEDS:-12345 777 42}"

for seed in $SEEDS; do
  echo "== schemathesis seed=$seed =="
  schemathesis run "$SPEC" -u "$BASE_URL" -n "$EXAMPLES" --phases fuzzing --seed "$seed" -w 1
done
