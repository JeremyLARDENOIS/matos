@id("deny-writes-above-agent-autonomy")
forbid (
  principal,
  action in [
    Matos::Action::"card.execute",
    Matos::Action::"agent.run"
  ],
  resource
)
when {
  context.allow_writes && context.agent_autonomy != "auto"
};
