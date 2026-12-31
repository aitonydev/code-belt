-- dialect: postgresql
CREATE TABLE people (id int PRIMARY KEY);
CREATE TABLE visits (owner int, FOREIGN KEY (owner) REFERENCES people (id));
CREATE INDEX people_id ON people (id);
SELECT * FROM people;
ALTER TABLE visits ADD CONSTRAINT visits_owner_pending FOREIGN KEY (owner)
  REFERENCES people (id) NOT /* deferred validation */ VALID;
