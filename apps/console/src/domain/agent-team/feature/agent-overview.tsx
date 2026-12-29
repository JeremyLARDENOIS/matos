import type { ComponentProps } from 'react'
import { useAgentUsage } from '#/domain/agent-team/hooks/use-agent-usage'
import { OverviewTab } from '#/domain/agent-team/ui/overview-tab'
import { useMoney } from '#/domain/organization/hooks/use-money'

type Props = Omit<ComponentProps<typeof OverviewTab>, 'usage' | 'money'>

export function AgentOverview(props: Props) {
	const usage = useAgentUsage(props.agent.id, props.agent.created_at)
	const money = useMoney()
	return <OverviewTab {...props} usage={usage} money={money} />
}
