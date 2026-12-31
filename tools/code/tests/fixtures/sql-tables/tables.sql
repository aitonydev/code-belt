-- dialect: postgresql
CREATE TABLE people (id int PRIMARY KEY);
CREATE TABLE orders (id int, owner int REFERENCES people (id));
CREATE INDEX orders_owner ON orders (owner);
CREATE VIEW recent AS SELECT id FROM orders;
GRANT SELECT ON people TO reader;
GRANT SELECT, UPDATE ON TABLE orders TO writer;
REVOKE INSERT ON people FROM writer;
COMMENT ON TABLE people IS 'people';
COMMENT ON COLUMN orders.owner IS 'owner';
COMMENT ON INDEX orders_owner IS 'index';
DROP TABLE IF EXISTS stale;
DROP VIEW old_view;
DROP INDEX stale_idx;
TRUNCATE TABLE orders;
DROP TRIGGER audit ON people;
