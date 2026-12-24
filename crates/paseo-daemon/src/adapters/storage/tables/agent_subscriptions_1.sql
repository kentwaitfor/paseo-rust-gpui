CREATE TABLE agent_subscriptions (
  id TEXT PRIMARY KEY,
  subscriber_agent_id TEXT NOT NULL,
  target_agent_id TEXT NOT NULL,
  target_server_id TEXT,
  bound_to_parent INTEGER NOT NULL CHECK (bound_to_parent IN (0, 1)),
  last_notified_turn_id TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE UNIQUE INDEX agent_subscriptions_edge_idx
  ON agent_subscriptions (subscriber_agent_id, target_agent_id, COALESCE(target_server_id, ''));

CREATE INDEX agent_subscriptions_target_idx
  ON agent_subscriptions (target_agent_id, COALESCE(target_server_id, ''));

CREATE INDEX agent_subscriptions_subscriber_idx
  ON agent_subscriptions (subscriber_agent_id);
