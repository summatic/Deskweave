-- The bot in charge of the node, by its id. Empty without one, and for runs from before this was kept.
ALTER TABLE run_nodes ADD COLUMN bot TEXT;
