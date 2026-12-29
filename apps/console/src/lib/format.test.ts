import { describe, expect, it } from 'vitest'
import {
	formatCents,
	formatClock,
	formatCost,
	formatCount,
	formatDate,
	formatDateLong,
	formatDateNumeric,
	formatDateTimeFull,
	formatDateTimeLong,
	formatDateTimeSeconds,
	formatDateTimeShort,
	formatDateTimeWeekday,
	formatDateTimeYear,
	formatDateUtc,
	formatDay,
	formatDayUtc,
	formatDurationPadded,
	formatDurationTrimmed,
	formatInstantShort,
	formatMebibytes,
	formatMonthTitleUtc,
	formatPercent,
	formatTime,
	formatTokens,
	formatUsd,
	formatWeekday,
	formatWeekdayUtc,
	formatWeekdayYearUtc,
	LANG,
	LOCALE,
	moneyToCents,
	relativeAge,
	relativeTime,
} from '#/lib/format'

const INSTANT = new Date(2026, 11, 23, 14, 5, 9)
const UTC = new Date('2026-12-23T00:00:00Z')
const NBSP = ' '
const NNBSP = ' '

describe('locale', () => {
	it('exposes the locale and the language', () => {
		expect(LOCALE).toBe('fr-FR')
		expect(LANG).toBe('fr')
	})
})

describe('numbers', () => {
	it('formats counts with the french grouping', () => {
		expect(formatCount(1234567.5)).toBe(`1${NNBSP}234${NNBSP}567,5`)
	})
	it('formats tokens with k and M suffixes', () => {
		expect(formatTokens(950)).toBe('950')
		expect(formatTokens(1500)).toBe('1,5 k')
		expect(formatTokens(2_500_000)).toBe('2,5 M')
	})
	it('formats costs from micros with a plain space', () => {
		expect(formatCost(1_234_000)).toBe('1,23 $')
		expect(formatCost(0)).toBe('0,00 $')
	})
	it('formats cents and raw dollars keeping the non breaking space', () => {
		expect(formatCents(123)).toBe(`1,23${NBSP}$`)
		expect(formatUsd(1.23)).toBe(`1,23${NBSP}$`)
	})
	it('converts costs, cents and amounts to the organization currency', () => {
		const eur = { currency: 'EUR', rate: 0.9 }
		expect(formatCost(1_000_000, eur)).toBe(`0,90 €`)
		expect(formatCents(10_000, eur)).toBe(`90,00${NBSP}€`)
		expect(formatUsd(10, eur)).toBe(`9,00${NBSP}€`)
	})
	it('converts an amount entered in the currency back to USD cents', () => {
		expect(moneyToCents(90, { currency: 'EUR', rate: 0.9 })).toBe(10_000)
		expect(moneyToCents(12.34, { currency: 'USD', rate: 1 })).toBe(1234)
	})
	it('formats percentages without decimals', () => {
		expect(formatPercent(0.256)).toBe(`26${NBSP}%`)
	})
	it('formats mebibytes', () => {
		expect(formatMebibytes(1.5)).toBe('1,5 Mio')
		expect(formatMebibytes(1500)).toBe(`1${NNBSP}500 Mio`)
	})
})

describe('dates', () => {
	it('formats UTC variants', () => {
		expect(formatDateUtc(UTC)).toBe('23 déc. 2026')
		expect(formatDayUtc(UTC)).toBe('23 déc.')
		expect(formatWeekdayUtc(UTC)).toBe('mercredi 23 décembre')
		expect(formatWeekdayYearUtc(UTC)).toBe('mercredi 23 décembre 2026')
		expect(formatMonthTitleUtc(UTC)).toBe('décembre 2026')
	})
	it('formats local variants', () => {
		expect(formatDate(INSTANT)).toBe('23 déc. 2026')
		expect(formatDateLong(INSTANT)).toBe('23 décembre 2026')
		expect(formatDay(INSTANT)).toBe('23 déc.')
		expect(formatWeekday(INSTANT)).toBe('mercredi 23 décembre')
		expect(formatTime(INSTANT)).toBe('14:05')
	})
	it('formats date and time variants', () => {
		expect(formatDateTimeShort(INSTANT)).toBe('23 déc., 14:05')
		expect(formatDateTimeWeekday(INSTANT)).toBe('mer. 23 déc., 14:05')
		expect(formatDateTimeYear(INSTANT)).toBe('23 déc. 2026, 14:05')
		expect(formatInstantShort(INSTANT)).toBe('23/12/2026 14:05')
		expect(formatDateTimeLong(INSTANT)).toBe(`23 décembre 2026 à 14:05`)
		expect(formatDateTimeFull(INSTANT)).toBe(
			'mercredi 23 décembre 2026 à 14:05:09',
		)
	})
	it('matches the bare locale methods', () => {
		expect(formatDateTimeSeconds(INSTANT)).toBe(INSTANT.toLocaleString(LOCALE))
		expect(formatDateNumeric(INSTANT)).toBe(INSTANT.toLocaleDateString(LOCALE))
		expect(formatDateNumeric(INSTANT)).toBe('23/12/2026')
	})
	it('accepts iso strings and timestamps', () => {
		expect(formatDateUtc('2026-12-23T00:00:00Z')).toBe('23 déc. 2026')
		expect(formatDateUtc(UTC.getTime())).toBe('23 déc. 2026')
	})
})

describe('relative time', () => {
	const now = Date.parse('2026-12-23T12:00:00Z')
	it('formats ages', () => {
		expect(relativeAge('2026-12-23T11:59:30Z', now)).toBe("à l'instant")
		expect(relativeAge('2026-12-23T11:15:00Z', now)).toBe('il y a 45 min')
		expect(relativeAge('2026-12-23T09:00:00Z', now)).toBe('il y a 3 h')
		expect(relativeAge('2026-12-20T12:00:00Z', now)).toBe('il y a 3 j')
		expect(relativeAge('nope', now)).toBe('')
	})
	it('formats future and past', () => {
		expect(relativeTime('2026-12-23T12:00:20Z', now)).toBe(
			"dans moins d'une minute",
		)
		expect(relativeTime('2026-12-23T12:45:00Z', now)).toBe('dans 45 min')
		expect(relativeTime('2026-12-23T15:00:00Z', now)).toBe('dans 3 h')
		expect(relativeTime('2026-12-26T12:00:00Z', now)).toBe('dans 3 j')
		expect(relativeTime('2026-12-23T09:00:00Z', now)).toBe('il y a 3 h')
		expect(relativeTime('nope', now)).toBe('')
	})
})

describe('durations', () => {
	it('trims a zero remainder', () => {
		expect(formatDurationTrimmed(45_000)).toBe('45 s')
		expect(formatDurationTrimmed(120_000)).toBe('2 min')
		expect(formatDurationTrimmed(125_000)).toBe('2 min 05')
		expect(formatDurationTrimmed(3_600_000)).toBe('1 h')
		expect(formatDurationTrimmed(3_900_000)).toBe('1 h 05')
	})
	it('always pads', () => {
		expect(formatDurationPadded(45)).toBe('45 s')
		expect(formatDurationPadded(120)).toBe('2 min 00')
		expect(formatDurationPadded(125)).toBe('2 min 05')
		expect(formatDurationPadded(3600)).toBe('1 h 00')
	})
	it('reads like a clock in a player', () => {
		expect(formatClock(0)).toBe('0:00')
		expect(formatClock(65.9)).toBe('1:05')
		expect(formatClock(3725)).toBe('1:02:05')
	})
})
