-- What was said, ordered or decided is written once. Triggers refuse any other change, so a
-- mistake is corrected by a new row that names the old one. `state`, `stage` and `error` hold the
-- current value, and `events` says how it came about.

CREATE TABLE turns (
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  id TEXT NOT NULL UNIQUE,
  -- Made by the page for each message, so that sending one twice adds one turn.
  request TEXT UNIQUE,
  speaker TEXT NOT NULL CHECK (speaker IN ('user', 'secretary')),
  text TEXT NOT NULL,
  at INTEGER NOT NULL,
  -- The user's turn that this one answers.
  answers TEXT UNIQUE REFERENCES turns(id),
  -- The task that this answer handed to a lead.
  task TEXT UNIQUE REFERENCES tasks(id),
  state TEXT NOT NULL CHECK (state IN ('waiting', 'done', 'failed')),
  error TEXT,
  CHECK ((speaker = 'user') = (request IS NOT NULL)),
  CHECK ((speaker = 'user') = (answers IS NULL))
) STRICT;

CREATE TABLE tasks (
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  id TEXT NOT NULL UNIQUE,
  -- With the user's own words, limits and exclusions.
  "order" TEXT NOT NULL CHECK (json_valid("order")),
  created INTEGER NOT NULL,
  updated INTEGER NOT NULL,
  state TEXT NOT NULL CHECK (state IN ('waiting', 'running', 'feedback', 'done', 'failed')),
  stage TEXT CHECK (stage IN ('planning', 'running', 'reporting')),
  error TEXT
) STRICT;

-- One pass of the lead over a task. Everything here is filled in once.
CREATE TABLE passes (
  task TEXT NOT NULL REFERENCES tasks(id),
  number INTEGER NOT NULL,
  plan TEXT CHECK (json_valid(plan)),
  workflow TEXT UNIQUE,
  run TEXT,
  workspace TEXT,
  -- With the whole text of the artifact, because agents can change the file.
  report TEXT CHECK (json_valid(report)),
  artifact TEXT,
  remark TEXT CHECK (json_valid(remark)),
  cancelled INTEGER NOT NULL DEFAULT 0 CHECK (cancelled IN (0, 1)),
  PRIMARY KEY (task, number)
) STRICT;

CREATE TABLE events (
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  at INTEGER NOT NULL,
  kind TEXT NOT NULL,
  turn TEXT REFERENCES turns(id),
  task TEXT REFERENCES tasks(id),
  body TEXT NOT NULL CHECK (json_valid(body)),
  -- The event that this one sets right.
  corrects INTEGER UNIQUE REFERENCES events(seq)
) STRICT;

CREATE INDEX events_by_time ON events(at);
CREATE INDEX events_of_task ON events(task, seq);

CREATE TRIGGER turns_keep BEFORE UPDATE OF seq, id, request, speaker, text, at, answers, task ON turns
BEGIN SELECT RAISE(ABORT, 'a turn keeps its words'); END;
CREATE TRIGGER turns_stay BEFORE DELETE ON turns
BEGIN SELECT RAISE(ABORT, 'turns are only added'); END;
CREATE TRIGGER tasks_keep BEFORE UPDATE OF seq, id, "order", created ON tasks
BEGIN SELECT RAISE(ABORT, 'a task keeps its order'); END;
CREATE TRIGGER tasks_stay BEFORE DELETE ON tasks
BEGIN SELECT RAISE(ABORT, 'tasks are only added'); END;
CREATE TRIGGER passes_keep BEFORE UPDATE ON passes
WHEN old.task IS NOT new.task OR old.number IS NOT new.number
  OR (old.plan IS NOT NULL AND old.plan IS NOT new.plan)
  OR (old.workflow IS NOT NULL AND old.workflow IS NOT new.workflow)
  OR (old.run IS NOT NULL AND old.run IS NOT new.run)
  OR (old.workspace IS NOT NULL AND old.workspace IS NOT new.workspace)
  OR (old.report IS NOT NULL AND old.report IS NOT new.report)
  OR (old.artifact IS NOT NULL AND old.artifact IS NOT new.artifact)
  OR (old.remark IS NOT NULL AND old.remark IS NOT new.remark)
  OR old.cancelled > new.cancelled
BEGIN SELECT RAISE(ABORT, 'a pass is filled in once'); END;
CREATE TRIGGER passes_stay BEFORE DELETE ON passes
BEGIN SELECT RAISE(ABORT, 'passes are only added'); END;
CREATE TRIGGER events_keep BEFORE UPDATE ON events
BEGIN SELECT RAISE(ABORT, 'events are only added'); END;
CREATE TRIGGER events_stay BEFORE DELETE ON events
BEGIN SELECT RAISE(ABORT, 'events are only added'); END;
