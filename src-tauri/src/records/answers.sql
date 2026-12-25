-- What agents in channels answered to the secretary's messages, and what the secretary told the user
-- about it. One row holds what came in together. The words are kept as they came.
CREATE TABLE answers (
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  id TEXT NOT NULL UNIQUE,
  send TEXT NOT NULL REFERENCES sends(id),
  -- Slack's time of the last message in it.
  ts TEXT NOT NULL,
  text TEXT NOT NULL,
  at INTEGER NOT NULL,
  -- Whether the secretary has read it, like the state of a user's turn.
  state TEXT NOT NULL CHECK (state IN ('waiting', 'done', 'failed')),
  error TEXT,
  report TEXT,
  -- Which agent and model wrote the report, as JSON.
  model TEXT CHECK (json_valid(model)),
  UNIQUE (send, ts),
  CHECK ((state = 'done') = (report IS NOT NULL))
) STRICT;

CREATE TRIGGER answers_keep BEFORE UPDATE OF seq, id, send, ts, text, at ON answers
BEGIN SELECT RAISE(ABORT, 'an answer keeps its words'); END;
CREATE TRIGGER answers_end BEFORE UPDATE ON answers WHEN OLD.state = 'done'
BEGIN SELECT RAISE(ABORT, 'a report is kept'); END;
CREATE TRIGGER answers_stay BEFORE DELETE ON answers
BEGIN SELECT RAISE(ABORT, 'answers are only added'); END;
