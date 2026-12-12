#!/usr/bin/env bash
# 契约测试：对运行中的服务跑 schemathesis。
#
# 前置：
#   1. 契约子模块已应用 v1.1 补丁：git -C docs/feel-contracts apply ../contracts/v1.1.patch
#   2. 服务已启动，且已 seed 演示数据、ENABLE_DEV_API=true
#
# 单 worker 运行：/dev/reset 会清空数据，多 worker 会与其它用例互相干扰。
set -euo pipefail

SPEC="${CONTRACT_SPEC:-docs/feel-contracts/openapi.yaml}"
BASE_URL="${CONTRACT_BASE_URL:-http://127.0.0.1:8080/api/v1}"
EXAMPLES="${CONTRACT_EXAMPLES:-15}"

schemathesis run "$SPEC" -u "$BASE_URL" -n "$EXAMPLES" --phases fuzzing -w 1
