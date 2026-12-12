# 契约 v1.1 补丁

`v1.1.patch` 是针对 `docs/feel-contracts`（子模块，v1.0.0）的**叠加补丁**：
子模块本身保持与上游一致，补丁以 overlay 形式存在，应用 / 撤销都是一条命令。

## 为什么是补丁而不是直接改子模块

子模块指向独立仓库的提交；直接改工作区会让父仓库引用一个只在本地存在的提交。
补丁在 CI 与本地按需应用，随时可撤销，等契约仓库正式发版后再把子模块指针切到 v1.1。

## 应用与撤销

```sh
# 在仓库根目录
git -C docs/feel-contracts apply ../contracts/v1.1.patch   # 应用
git -C docs/feel-contracts checkout -- .                    # 撤销
```

CI 中由 `.github/workflows/ci.yml` 的「应用 v1.1 契约补丁」步骤自动完成。

## 补丁内容

只补声明、不改现有语义：

- **公开读接口补 `security: []`**（G-01）：`/community/*`、`/works/{id}`、`/works/{id}/views`、
  `/works/{id}/comments`（GET）、`/users/{id}`、`/badges/{grantId}` —— 与「游客可读」一致。
- **写接口补缺失的错误声明**（G-02）：`/me*`、`/auth/logout`、`/comments/{id}` 的 401；
  收藏 / 点赞 / 阅读 / 评论 / 反馈的 404；非法标识的 400。
- **标识参数补格式约束**：路径 `id` 与 `articleId` / `userId` 增加
  `minLength: 1`、`maxLength: 200`、`pattern: '^[A-Za-z0-9_-]+$'`，
  与服务端 `is_valid_id` 校验一致（PostgreSQL text 不接受 NUL）。
- **`/dev/*`** 补 `security: []` 与 400 / 404 声明；`simulate-reads.count` 增加
  `maximum: 100000`（实现有同样的上限）。
- **`Session` 增加可选 `token`**（G-14），与登录响应一致。

## 未纳入 v1.1（留待 v2）

`Work.body` 在列表里返回全文（G-05，建议拆 `WorkSummary`）、`CommunityArticle` 未被任何端点引用（G-04）、
分页（G-08）、UV 与 T+1 的时区（G-12）。详见 [../docs/design/system-design.md §12](../docs/design/system-design.md)。

## 补丁是手写生成的吗

不是。它由一份临时脚本（`.dev/patch_contract.py`，不提交）对 `openapi.yaml` / `CHANGELOG.md`
做定点修改后 `git diff` 生成，保证格式与行尾一致；应用前用 `git apply --check` 校验。
