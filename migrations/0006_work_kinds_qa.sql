-- 0006: 作品类型增加问答（单独提交后再在后续迁移/查询中使用新枚举值）

ALTER TYPE work_kind ADD VALUE 'question';
ALTER TYPE work_kind ADD VALUE 'answer';
