-- Which agent and model gave an answer, as JSON. Empty for the user's words and for answers from
-- before this was kept.
ALTER TABLE turns ADD COLUMN model TEXT CHECK (json_valid(model));

CREATE TRIGGER turns_keep_model BEFORE UPDATE OF model ON turns
BEGIN SELECT RAISE(ABORT, 'a turn keeps its words'); END;
