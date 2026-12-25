-- KakaoTalk's own number of a message that came from a notification, so that it is kept once.
ALTER TABLE room_messages ADD COLUMN log INTEGER;
-- Who wrote it. NULL if it is not known, or if the room is named after them.
ALTER TABLE room_messages ADD COLUMN sender TEXT;

CREATE INDEX room_messages_by_log ON room_messages (room, log) WHERE log IS NOT NULL;
