@id("registry-agent-delegates-cards")
permit (
  principal,
  action == Matos::Action::"card.delegate",
  resource
)
when {
  context.actor_kind == "registry" && context has actor &&
  context.organization == resource.organization
};
