import { describe, expect, it } from 'vitest'
import type { RepositoriesState } from '#/domain/integrations/hooks/use-github'
import { repositoryOffer } from '#/domain/tasks/repository-offer'
import { agent } from '#/domain/tasks/test-fixtures'

const ready = (...names: string[]): RepositoriesState => ({
	kind: 'ready',
	repositories: names.map((full_name) => ({
		full_name,
		html_url: '',
		name: full_name,
		owner: '',
		private: false,
	})),
})

const STATE = ready('acme/web', 'acme/api', 'acme/docs')
const lead = (extra = {}) => agent('a1', 'Lead', extra)

describe('repositoryOffer', () => {
	it('puts the granted repositories first, whatever their case, then the others sorted', () => {
		expect(
			repositoryOffer({
				state: STATE,
				agent: lead({ repository_grants: ['Acme/Web', 'acme/gone'] }),
				chosen: [],
			}).groups,
		).toEqual([
			{ label: 'Autorisés pour Lead', names: ['Acme/Web'] },
			{ label: 'Autres dépôts', names: ['acme/api', 'acme/docs'] },
		])
	})

	it('lists every reachable repository for an agent granted none', () => {
		expect(
			repositoryOffer({ state: STATE, agent: lead(), chosen: [] }),
		).toMatchObject({
			groups: [
				{
					label: 'Dépôts accessibles',
					names: ['acme/api', 'acme/docs', 'acme/web'],
				},
			],
			hint: "Sans choix, Lead n'accède à aucun dépôt.",
		})
	})

	it('keeps a subtask made by an agent on the grants and what it was handed', () => {
		const offer = repositoryOffer({
			state: STATE,
			agent: lead({ repository_grants: ['acme/web'] }),
			chosen: ['acme/api'],
			restricted: true,
		})
		expect(offer.groups.map((group) => group.names)).toEqual([
			['acme/web'],
			['acme/api'],
		])
		expect(offer.hint).toMatch(/^Sous-tâche créée par un agent/)
	})

	it.each([
		[
			{ connector_grants: ['notion'], repository_grants: ['acme/web'] },
			/sans dépôt/,
		],
		[
			{
				repository_grants: ['o/1', 'o/2', 'o/3', 'o/4', 'o/5', 'o/6'],
			},
			/6 sont autorisés, une tâche en prend 5/,
		],
		[{ repository_grants: ['acme/web'] }, /travaille sur ses dépôts autorisés/],
	])('says what %j does without a choice', (extra, expected) => {
		expect(
			repositoryOffer({ state: STATE, agent: lead(extra), chosen: [] }).hint,
		).toMatch(expected)
	})

	it('warns that connectors are left out on a chosen repository, unless it delegates', () => {
		const hint = (extra: object) =>
			repositoryOffer({
				state: STATE,
				agent: lead({ connector_grants: ['notion'], ...extra }),
				chosen: ['acme/web'],
			}).hint
		expect(hint({})).toMatch(/sans ses connecteurs/)
		expect(hint({ config: { canDeleg: true } })).not.toMatch(/connecteurs/)
	})
})
