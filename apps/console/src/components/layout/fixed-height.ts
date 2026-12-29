export function fillsScreen(
	pathname: string,
	search: Readonly<Record<string, unknown>>,
): boolean {
	if (pathname === '/tasks' || pathname === '/tasks/') {
		return search.vue === 'tableau'
	}
	return pathname.startsWith('/tasks/')
}
