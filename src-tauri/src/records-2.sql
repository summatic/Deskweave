-- Long conversations: chats beside the main one, where a new topic began, and digests. All keep
-- every turn as it was said.

CREATE TABLE sides (
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  id TEXT NOT NULL UNIQUE,
  title TEXT NOT NULL,
  -- The last turn of the main conversation that the chat knows.
  after TEXT REFERENCES turns(id),
  at INTEGER NOT NULL,
  closed INTEGER NOT NULL CHECK (closed IN (0, 1))
) STRICT;

-- NULL is the main conversation.
ALTER TABLE turns ADD COLUMN side TEXT REFERENCES sides(id);
-- The side chat that the user took this conclusion from. It needs no answer.
ALTER TABLE turns ADD COLUMN adopted TEXT REFERENCES sides(id);

CREATE TABLE topics (
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  after TEXT NOT NULL UNIQUE REFERENCES turns(id),
  at INTEGER NOT NULL
) STRICT;

CREATE TABLE digests (
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  id TEXT NOT NULL UNIQUE,
  side TEXT REFERENCES sides(id),
  through TEXT NOT NULL REFERENCES turns(id),
  -- The whole digest, as in memory.rs.
  body TEXT NOT NULL CHECK (json_valid(body))
) STRICT;

CREATE TRIGGER turns_keep_side BEFORE UPDATE OF side, adopted ON turns
BEGIN SELECT RAISE(ABORT, 'a turn keeps its place'); END;
CREATE TRIGGER sides_keep BEFORE UPDATE OF seq, id, title, after, at ON sides
BEGIN SELECT RAISE(ABORT, 'a side chat keeps its place'); END;
CREATE TRIGGER sides_stay BEFORE DELETE ON sides
BEGIN SELECT RAISE(ABORT, 'side chats are only added'); END;
CREATE TRIGGER topics_keep BEFORE UPDATE ON topics
BEGIN SELECT RAISE(ABORT, 'topics are only added'); END;
CREATE TRIGGER topics_stay BEFORE DELETE ON topics
BEGIN SELECT RAISE(ABORT, 'topics are only added'); END;
CREATE TRIGGER digests_keep BEFORE UPDATE ON digests
BEGIN SELECT RAISE(ABORT, 'digests are only added'); END;
CREATE TRIGGER digests_stay BEFORE DELETE ON digests
BEGIN SELECT RAISE(ABORT, 'digests are only added'); END;
