-- 0008: 方案 B——类型专属字段迁到扩展表，works 只保留公共字段。
--
-- 扩展表用 (work_id, kind) 复合外键保证「扩展行与 works.kind 一致」；
-- 回答的问题指向同样用 (question_id, question_kind) 复合外键保证目标必须是 question。

ALTER TABLE works ADD CONSTRAINT works_id_kind_key UNIQUE (id, kind);

CREATE TABLE work_videos (
    work_id          text PRIMARY KEY REFERENCES works (id) ON DELETE CASCADE,
    kind             work_kind NOT NULL DEFAULT 'video' CHECK (kind = 'video'),
    duration_seconds integer NOT NULL CHECK (duration_seconds > 0),
    CONSTRAINT work_videos_kind_match FOREIGN KEY (work_id, kind) REFERENCES works (id, kind)
);

CREATE TABLE work_answers (
    work_id       text PRIMARY KEY REFERENCES works (id) ON DELETE CASCADE,
    kind          work_kind NOT NULL DEFAULT 'answer' CHECK (kind = 'answer'),
    question_id   text NOT NULL,
    question_kind work_kind NOT NULL DEFAULT 'question' CHECK (question_kind = 'question'),
    CONSTRAINT work_answers_kind_match FOREIGN KEY (work_id, kind) REFERENCES works (id, kind),
    CONSTRAINT work_answers_question_match
        FOREIGN KEY (question_id, question_kind) REFERENCES works (id, kind)
);

CREATE INDEX work_answers_question_idx ON work_answers (question_id);

-- 回填历史数据
INSERT INTO work_videos (work_id, duration_seconds)
SELECT id, duration_seconds FROM works
WHERE kind = 'video' AND duration_seconds IS NOT NULL;

INSERT INTO work_answers (work_id, question_id)
SELECT w.id, w.question_id FROM works w
WHERE w.kind = 'answer' AND w.question_id IS NOT NULL
  AND EXISTS (
      SELECT 1 FROM works q WHERE q.id = w.question_id AND q.kind = 'question'
  );

-- 移除类型专属列（旧索引随列一起删除）
ALTER TABLE works DROP COLUMN duration_seconds;
ALTER TABLE works DROP COLUMN question_id;
