export const LOCALE = 'fr-FR'
export const LANG = LOCALE.split('-')[0] ?? LOCALE

const MICROS = 1_000_000

type Instant = Date | number | string

const NUMBER = new Intl.NumberFormat(LOCALE)
const PERCENT = new Intl.NumberFormat(LOCALE, {
	style: 'percent',
	maximumFractionDigits: 0,
})

const DATE = new Intl.DateTimeFormat(LOCALE, {
	day: 'numeric',
	month: 'short',
	year: 'numeric',
})
const DATE_UTC = new Intl.DateTimeFormat(LOCALE, {
	day: 'numeric',
	month: 'short',
	year: 'numeric',
	timeZone: 'UTC',
})
const DATE_LONG = new Intl.DateTimeFormat(LOCALE, {
	day: 'numeric',
	month: 'long',
	year: 'numeric',
})
const DAY = new Intl.DateTimeFormat(LOCALE, { day: 'numeric', month: 'short' })
const DAY_UTC = new Intl.DateTimeFormat(LOCALE, {
	day: 'numeric',
	month: 'short',
	timeZone: 'UTC',
})
const WEEKDAY = new Intl.DateTimeFormat(LOCALE, {
	weekday: 'long',
	day: 'numeric',
	month: 'long',
})
const WEEKDAY_UTC = new Intl.DateTimeFormat(LOCALE, {
	weekday: 'long',
	day: 'numeric',
	month: 'long',
	timeZone: 'UTC',
})
const WEEKDAY_YEAR_UTC = new Intl.DateTimeFormat(LOCALE, {
	weekday: 'long',
	day: 'numeric',
	month: 'long',
	year: 'numeric',
	timeZone: 'UTC',
})
const MONTH_TITLE_UTC = new Intl.DateTimeFormat(LOCALE, {
	month: 'long',
	year: 'numeric',
	timeZone: 'UTC',
})
const TIME = new Intl.DateTimeFormat(LOCALE, {
	hour: '2-digit',
	minute: '2-digit',
})
const DATETIME_SHORT = new Intl.DateTimeFormat(LOCALE, {
	day: 'numeric',
	month: 'short',
	hour: '2-digit',
	minute: '2-digit',
})
const DATETIME_WEEKDAY = new Intl.DateTimeFormat(LOCALE, {
	weekday: 'short',
	day: 'numeric',
	month: 'short',
	hour: '2-digit',
	minute: '2-digit',
})
const DATETIME_YEAR = new Intl.DateTimeFormat(LOCALE, {
	day: 'numeric',
	month: 'short',
	year: 'numeric',
	hour: '2-digit',
	minute: '2-digit',
})
const INSTANT_SHORT = new Intl.DateTimeFormat(LOCALE, {
	dateStyle: 'short',
	timeStyle: 'short',
})
const DATETIME_LONG = new Intl.DateTimeFormat(LOCALE, {
	dateStyle: 'long',
	timeStyle: 'short',
})
const DATETIME_FULL = new Intl.DateTimeFormat(LOCALE, {
	dateStyle: 'full',
	timeStyle: 'medium',
})
const DATETIME_FULL_NUMERIC = new Intl.DateTimeFormat(LOCALE, {
	year: 'numeric',
	month: 'numeric',
	day: 'numeric',
	hour: 'numeric',
	minute: 'numeric',
	second: 'numeric',
})
const DATE_NUMERIC = new Intl.DateTimeFormat(LOCALE, {
	year: 'numeric',
	month: 'numeric',
	day: 'numeric',
})

export interface Money {
	currency: string
	rate: number
}

export const USD_MONEY: Money = { currency: 'USD', rate: 1 }

const CURRENCIES = new Map<string, Intl.NumberFormat>()

function currencyFormat(currency: string): Intl.NumberFormat {
	const known = CURRENCIES.get(currency)
	if (known) return known
	const created = new Intl.NumberFormat(LOCALE, {
		style: 'currency',
		currency,
		currencyDisplay: 'narrowSymbol',
	})
	CURRENCIES.set(currency, created)
	return created
}

export const usdToMoney = (usd: number, money: Money): number =>
	usd * money.rate

export const moneyToUsd = (amount: number, money: Money): number =>
	amount / money.rate

export const moneyToCents = (amount: number, money: Money): number =>
	Math.round((amount / money.rate) * 100)

export const centsToMoney = (cents: number, money: Money): number =>
	(cents / 100) * money.rate

const at = (value: Instant): Date =>
	value instanceof Date ? value : new Date(value)

export const formatCount = (value: number): string => NUMBER.format(value)

export const formatUsd = (amount: number, money: Money = USD_MONEY): string =>
	currencyFormat(money.currency).format(usdToMoney(amount, money))

export const formatCost = (micros: number, money: Money = USD_MONEY): string =>
	formatUsd(micros / MICROS, money).replace(/ /g, ' ')

export const formatCents = (cents: number, money: Money = USD_MONEY): string =>
	formatUsd(cents / 100, money)

export function formatTokens(value: number): string {
	if (value >= MICROS) return `${NUMBER.format(value / MICROS)} M`
	if (value >= 1000) return `${NUMBER.format(Math.round(value / 100) / 10)} k`
	return NUMBER.format(value)
}

export const formatPercent = (ratio: number): string => PERCENT.format(ratio)

export const formatDate = (value: Instant): string => DATE.format(at(value))
export const formatDateUtc = (value: Instant): string =>
	DATE_UTC.format(at(value))
export const formatDateLong = (value: Instant): string =>
	DATE_LONG.format(at(value))
export const formatDay = (value: Instant): string => DAY.format(at(value))
export const formatDayUtc = (value: Instant): string =>
	DAY_UTC.format(at(value))
export const formatWeekday = (value: Instant): string =>
	WEEKDAY.format(at(value))
export const formatWeekdayUtc = (value: Instant): string =>
	WEEKDAY_UTC.format(at(value))
export const formatWeekdayYearUtc = (value: Instant): string =>
	WEEKDAY_YEAR_UTC.format(at(value))
export const formatMonthTitleUtc = (value: Instant): string =>
	MONTH_TITLE_UTC.format(at(value))
export const formatTime = (value: Instant): string => TIME.format(at(value))
export const formatDateTimeShort = (value: Instant): string =>
	DATETIME_SHORT.format(at(value))
export const formatDateTimeWeekday = (value: Instant): string =>
	DATETIME_WEEKDAY.format(at(value))
export const formatDateTimeYear = (value: Instant): string =>
	DATETIME_YEAR.format(at(value))
export const formatInstantShort = (value: Instant): string =>
	INSTANT_SHORT.format(at(value))
export const formatDateTimeLong = (value: Instant): string =>
	DATETIME_LONG.format(at(value))
export const formatDateTimeFull = (value: Instant): string =>
	DATETIME_FULL.format(at(value))
export const formatDateTimeSeconds = (value: Instant): string =>
	DATETIME_FULL_NUMERIC.format(at(value))
export const formatDateNumeric = (value: Instant): string =>
	DATE_NUMERIC.format(at(value))

export const formatMebibytes = (mebibytes: number): string =>
	`${NUMBER.format(mebibytes)} Mio`

export function relativeAge(iso: string, now: number = Date.now()): string {
	const seconds = Math.max(0, (now - Date.parse(iso)) / 1000)
	if (Number.isNaN(seconds)) return ''
	if (seconds < 60) return "à l'instant"
	const minutes = Math.floor(seconds / 60)
	if (minutes < 60) return `il y a ${minutes} min`
	const hours = Math.floor(minutes / 60)
	if (hours < 24) return `il y a ${hours} h`
	return `il y a ${Math.floor(hours / 24)} j`
}

export function relativeTime(iso: string, now: number = Date.now()): string {
	const delta = Date.parse(iso) - now
	if (Number.isNaN(delta)) return ''
	if (delta <= 0) return relativeAge(iso, now)
	const minutes = Math.round(delta / 60_000)
	if (minutes < 1) return "dans moins d'une minute"
	if (minutes < 60) return `dans ${minutes} min`
	const hours = Math.round(minutes / 60)
	if (hours < 24) return `dans ${hours} h`
	return `dans ${Math.round(hours / 24)} j`
}

export function formatDurationTrimmed(ms: number): string {
	const seconds = Math.max(0, Math.round(ms / 1000))
	if (seconds < 60) return `${seconds} s`
	const minutes = Math.floor(seconds / 60)
	if (minutes < 60) {
		const rest = seconds % 60
		return rest > 0
			? `${minutes} min ${String(rest).padStart(2, '0')}`
			: `${minutes} min`
	}
	const hours = Math.floor(minutes / 60)
	const rest = minutes % 60
	return rest > 0 ? `${hours} h ${String(rest).padStart(2, '0')}` : `${hours} h`
}

export function formatDurationPadded(seconds: number): string {
	if (seconds < 60) return `${seconds} s`
	const minutes = Math.floor(seconds / 60)
	if (minutes < 60)
		return `${minutes} min ${String(seconds % 60).padStart(2, '0')}`
	return `${Math.floor(minutes / 60)} h ${String(minutes % 60).padStart(2, '0')}`
}

export function formatClock(seconds: number): string {
	const whole = Math.floor(seconds)
	const hours = Math.floor(whole / 3600)
	const minutes = Math.floor((whole % 3600) / 60)
	const padded = String(whole % 60).padStart(2, '0')
	return hours > 0
		? `${hours}:${String(minutes).padStart(2, '0')}:${padded}`
		: `${minutes}:${padded}`
}
