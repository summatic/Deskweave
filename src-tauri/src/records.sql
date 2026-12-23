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

-- One pass of the lead over a task. What can still change is in `progress`, by name.
CREATE TABLE passes (
  task TEXT NOT NULL REFERENCES tasks(id),
  number INTEGER NOT NULL,
  progress TEXT NOT NULL CHECK (json_valid(progress)),
  PRIMARY KEY (task, number)
) STRICT;

-- What a pass came to, such as its plan, report and the user's remark. Written once. The report has
-- the whole text of the artifact, because agents can change the file.
CREATE TABLE outcomes (
  task TEXT NOT NULL,
  number INTEGER NOT NULL,
  name TEXT NOT NULL,
  value TEXT NOT NULL CHECK (json_valid(value)),
  PRIMARY KEY (task, number, name),
  FOREIGN KEY (task, number) REFERENCES passes(task, number)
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
CREATE TRIGGER passes_keep BEFORE UPDATE OF task, number ON passes
BEGIN SELECT RAISE(ABORT, 'a pass keeps its place'); END;
CREATE TRIGGER outcomes_keep BEFORE UPDATE ON outcomes
BEGIN SELECT RAISE(ABORT, 'outcomes are only added'); END;
CREATE TRIGGER outcomes_stay BEFORE DELETE ON outcomes
BEGIN SELECT RAISE(ABORT, 'outcomes are only added'); END;
CREATE TRIGGER passes_stay BEFORE DELETE ON passes
BEGIN SELECT RAISE(ABORT, 'passes are only added'); END;
CREATE TRIGGER events_keep BEFORE UPDATE ON events
BEGIN SELECT RAISE(ABORT, 'events are only added'); END;
CREATE TRIGGER events_stay BEFORE DELETE ON events
BEGIN SELECT RAISE(ABORT, 'events are only added'); END;
