# feel 文档

本目录存放 `feel` 项目的设计文档与使用说明。

## 目录约定

| 路径 | 内容 |
| --- | --- |
| `design/` | 设计文档、架构说明、RFC；当前有 [system-design.md](design/system-design.md)（依据契约 v1.0.0 的服务端工程设计） |
| `guides/` | 使用指南与教程 |
| `notes/` | 开发笔记、调研记录 |
| `feel-contracts/` | Git 子模块：[zuiyu1998/feel-contracts](https://github.com/zuiyu1998/feel-contracts)，接口契约与业务规则（openapi.yaml、endpoints.md 等），不在本仓库内直接修改 |

新建文档时请使用 Markdown（`.md`），文件名用小写短横线风格，例如 `parser-design.md`。

> 说明：Git 不跟踪空目录，因此各子目录在首次添加文档前不会被提交。
