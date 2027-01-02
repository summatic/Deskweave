-- What the user attached to a turn, as JSON: the name and where the app keeps its copy.
ALTER TABLE turns ADD COLUMN files TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(files));

CREATE TRIGGER turns_keep_files BEFORE UPDATE OF files ON turns
BEGIN SELECT RAISE(ABORT, 'a turn keeps its words'); END;
