@id("human-starts-runs-within-agent-autonomy")
permit (
  principal,
  action in [
    Matos::Action::"card.execute",
    Matos::Action::"agent.run"
  ],
  resource
)
when {
  context.actor_kind == "human" && !(context has actor) &&
  context.organization == resource.organization &&
  (!context.allow_writes || context.agent_autonomy == "auto")
};
