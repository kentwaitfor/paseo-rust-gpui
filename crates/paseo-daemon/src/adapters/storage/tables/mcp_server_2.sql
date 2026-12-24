ALTER TABLE mcp_server_credentials ADD COLUMN auth_kind TEXT NOT NULL DEFAULT 'token';
ALTER TABLE mcp_server_credentials ADD COLUMN redirect_host TEXT;
CREATE TABLE mcp_server_oauth_keys (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  signing_key TEXT NOT NULL,
  created_at TEXT NOT NULL
);
