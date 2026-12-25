-- What the app read in KakaoTalk rooms. Other people wrote it, so unlike the rest of the records it
-- can be deleted.
CREATE TABLE room_messages (
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  room TEXT NOT NULL,
  text TEXT NOT NULL,
  -- As KakaoTalk writes it. Empty if it is not known.
  time TEXT NOT NULL,
  -- When the app saw it, in Unix milliseconds.
  at INTEGER NOT NULL
) STRICT;

CREATE INDEX room_messages_by_room ON room_messages (room, seq);
