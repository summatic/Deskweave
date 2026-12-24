-- What was written to an agent in a channel outside, and what became of it. The words, the recipient
-- and the end are kept. Changed words are a new row that names the one it replaces.
CREATE TABLE sends (
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  id TEXT NOT NULL UNIQUE,
  -- Made by the page, so that sending one twice adds one row.
  request TEXT UNIQUE,
  author TEXT NOT NULL CHECK (author IN ('user', 'secretary')),
  -- The secretary's answer that it was written with.
  turn TEXT REFERENCES turns(id),
  replaces TEXT UNIQUE REFERENCES sends(id),
  channel TEXT NOT NULL,
  channel_name TEXT NOT NULL,
  agent TEXT NOT NULL,
  agent_name TEXT NOT NULL,
  text TEXT NOT NULL,
  at INTEGER NOT NULL,
  state TEXT NOT NULL
    CHECK (state IN ('new', 'feedback', 'sending', 'sent', 'failed', 'unknown', 'dropped')),
  -- Whether it went out by the user's rule and not by a decision about this one.
  automatic INTEGER NOT NULL DEFAULT 0,
  -- Why it waits, or why it did not go out.
  reason TEXT,
  link TEXT,
  CHECK ((author = 'secretary') = (turn IS NOT NULL))
) STRICT;

CREATE INDEX sends_to ON sends(channel, agent, seq);

CREATE TRIGGER sends_keep BEFORE UPDATE OF seq, id, request, author, turn, replaces, channel, channel_name, agent, agent_name, text, at ON sends
BEGIN SELECT RAISE(ABORT, 'a message keeps its words'); END;
CREATE TRIGGER sends_end BEFORE UPDATE ON sends WHEN OLD.state IN ('sent', 'dropped')
BEGIN SELECT RAISE(ABORT, 'the end of a message is kept'); END;
CREATE TRIGGER sends_stay BEFORE DELETE ON sends
BEGIN SELECT RAISE(ABORT, 'messages are only added'); END;
