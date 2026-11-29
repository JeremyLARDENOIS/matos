ALTER TABLE organizations
    ADD COLUMN default_agent_id UUID REFERENCES agents (id) ON DELETE SET NULL;
