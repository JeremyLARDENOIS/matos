@id("human-manages-own-or-any-as-admin")
permit (
  principal,
  action in [
    Matos::Action::"routine.manage",
    Matos::Action::"source.manage",
    Matos::Action::"approval.decide",
    Matos::Action::"approval.envelope.manage",
    Matos::Action::"skill.manage"
  ],
  resource
)
when {
  context.actor_kind == "human" && !(context has actor) &&
  context.organization == resource.organization &&
  (context.owned || context.is_admin)
};
