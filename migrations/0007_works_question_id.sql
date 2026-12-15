-- 0007: 回答关联问题（question_id 仅 kind = 'answer' 使用）

ALTER TABLE works ADD COLUMN question_id text REFERENCES works (id);

CREATE INDEX works_answers_idx ON works (question_id, published_at DESC, id DESC);
