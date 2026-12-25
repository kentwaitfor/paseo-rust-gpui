-- A comment
/* Another /* nested */
   one */
CREATE TABLE IF NOT EXISTS users (
  id BIGINT PRIMARY KEY, name varchar(255) NOT NULL DEFAULT 'it''s \' ok',
  "quoted name" text, `other` BLOB, born DATE, at timestamp
);
SELECT u.id, COUNT(*) AS total, x'1F', 0xFF, b'101', 0b11, 1.5e-3, .5, ..a, .name$1, 'open
 still' FROM users u
  LEFT JOIN orders o ON o.user_id = u.id AND o.total >= ? AND o.x <> :param
  WHERE born > DATE '2024-01-01' OR at < timestamp  "2024" OR name LIKE '%a_' AND NOT NULL IS unknown
  GROUP BY 1 HAVING count(*) > 10 ORDER BY total DESC LIMIT 5 ?; ? ;
INSERT INTO t VALUES (true, FALSE, null, {d '2024-01-01'}, @var, #x, [a], $1, a||b);
BEGIN; UPDATE t SET a = a - -1, b = a--comment
  , c = 5/2 /**/ ; END; date time bool ÉX
