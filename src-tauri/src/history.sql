-- What Evoroute's runs came to, kept here so that it can be looked up without Evoroute. A run that
-- was carried on ends more than once, and each end is a row of its own. The newest one counts.

CREATE TABLE runs (
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  run TEXT NOT NULL,
  -- The Evoroute run it stood at, which differs from `run` once the user has carried it on.
  part TEXT NOT NULL,
  status TEXT NOT NULL,
  -- Null for a job that was given to one agent.
  workflow TEXT,
  name TEXT NOT NULL,
  title TEXT NOT NULL,
  request TEXT NOT NULL,
  folder TEXT,
  begun INTEGER NOT NULL,
  ended INTEGER NOT NULL,
  UNIQUE (run, part, status)
) STRICT;

CREATE TABLE run_nodes (
  entry INTEGER NOT NULL REFERENCES runs(seq),
  place INTEGER NOT NULL,
  node TEXT NOT NULL,
  name TEXT NOT NULL,
  prompt TEXT NOT NULL,
  -- The nodes whose results it was given.
  after TEXT NOT NULL CHECK (json_valid(after)),
  status TEXT NOT NULL,
  -- What the user decided about its result.
  review TEXT CHECK (json_valid(review)),
  begun INTEGER,
  ended INTEGER,
  PRIMARY KEY (entry, node)
) STRICT;

CREATE TABLE attempts (
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  id TEXT NOT NULL UNIQUE,
  run TEXT NOT NULL,
  node TEXT NOT NULL,
  agent TEXT NOT NULL,
  model TEXT,
  effort TEXT,
  status TEXT NOT NULL,
  failure TEXT,
  begun INTEGER,
  ended INTEGER,
  output TEXT NOT NULL,
  checks TEXT NOT NULL CHECK (json_valid(checks))
) STRICT;

CREATE TABLE questions (
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  id TEXT NOT NULL UNIQUE,
  run TEXT NOT NULL,
  node TEXT,
  asked INTEGER NOT NULL,
  question TEXT NOT NULL,
  answered INTEGER,
  answer TEXT
) STRICT;

-- How the user wants an item of the work list to be shown. The newest row of an item counts.
CREATE TABLE listing (
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  at INTEGER NOT NULL,
  -- Its key in the work list, such as `task:…` or `document:…`.
  item TEXT NOT NULL,
  -- The user's own name for it.
  name TEXT,
  -- When the user took it off the list, and what it was called there.
  hidden INTEGER,
  title TEXT NOT NULL
) STRICT;

CREATE INDEX runs_by_time ON runs(begun);
CREATE INDEX attempts_of_run ON attempts(run, node);
CREATE INDEX questions_of_run ON questions(run);
CREATE INDEX listing_of_item ON listing(item, seq);

CREATE TRIGGER runs_keep BEFORE UPDATE ON runs
BEGIN SELECT RAISE(ABORT, 'runs are only added'); END;
CREATE TRIGGER runs_stay BEFORE DELETE ON runs
BEGIN SELECT RAISE(ABORT, 'runs are only added'); END;
CREATE TRIGGER run_nodes_keep BEFORE UPDATE ON run_nodes
BEGIN SELECT RAISE(ABORT, 'nodes are only added'); END;
CREATE TRIGGER run_nodes_stay BEFORE DELETE ON run_nodes
BEGIN SELECT RAISE(ABORT, 'nodes are only added'); END;
CREATE TRIGGER attempts_keep BEFORE UPDATE ON attempts
BEGIN SELECT RAISE(ABORT, 'attempts are only added'); END;
CREATE TRIGGER attempts_stay BEFORE DELETE ON attempts
BEGIN SELECT RAISE(ABORT, 'attempts are only added'); END;
CREATE TRIGGER questions_keep BEFORE UPDATE ON questions
BEGIN SELECT RAISE(ABORT, 'questions are only added'); END;
CREATE TRIGGER questions_stay BEFORE DELETE ON questions
BEGIN SELECT RAISE(ABORT, 'questions are only added'); END;
CREATE TRIGGER listing_keep BEFORE UPDATE ON listing
BEGIN SELECT RAISE(ABORT, 'the listing is only added to'); END;
CREATE TRIGGER listing_stay BEFORE DELETE ON listing
BEGIN SELECT RAISE(ABORT, 'the listing is only added to'); END;
